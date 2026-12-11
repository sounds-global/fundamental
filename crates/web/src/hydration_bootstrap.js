// The island bootstrap: load the wasm bundle, hydrate every island the server rendered,
// then **say so**.
//
// Mirrors `leptos-0.8.20/src/hydration/island_script.js` — the traversal below is that
// script's contract with the bundle (`mod[id](el)` per `<leptos-island>`, `$$on_hydrate`
// per `<leptos-children>`), not an invention of this crate's. Read the two files side by
// side whenever the Leptos version moves.
//
// Two deliberate differences, and both are the point. The traversal promise is **awaited**
// and published, where Leptos's line 63 discards it; and the `requestIdleCallback` gate
// Leptos wraps the whole bootstrap in is **gone**, because a request for spare time has no
// bound on a machine that has none. `hydration_script`'s rustdoc carries the reasoning.
(() => {
  const root = document.documentElement;

  /// Publish what state hydration is in, on the element and as an event.
  ///
  /// The attribute is the race-free half: a reader that arrives late still sees it. The
  /// event is for code that was already listening, and carries the same word.
  const declare = (state) => {
    root.setAttribute("data-hydration", state);
    document.dispatchEvent(
      new CustomEvent("fundamental:hydration", { detail: { state }, bubbles: true }),
    );
  };

  declare("pending");

  // Exactly one, and only on this origin. The page's Content Security Policy admits this
  // script by the hash of its text, so the text must not be steerable: an element injected
  // into the page with the same attribute, ahead of the real one, would otherwise hand it
  // an attacker's bundle URL to import. Two elements, or a bundle on another origin, is
  // refused rather than guessed between.
  const scripts = document.querySelectorAll("script[data-fundamental-hydration]");
  const script = scripts.length === 1 ? scripts[0] : null;
  const bundleUrl = script && script.getAttribute("data-bundle");
  const wasmUrl = script && script.getAttribute("data-wasm");
  const onThisOrigin = (url) => {
    try {
      return new URL(url, document.baseURI).origin === window.location.origin;
    } catch {
      return false;
    }
  };
  if (scripts.length > 1 || (bundleUrl && wasmUrl && !(onThisOrigin(bundleUrl) && onThisOrigin(wasmUrl)))) {
    declare("failed");
    console.error(
      "fundamental: the hydration bootstrap refused to load a bundle — the page carries more " +
        "than one hydration element, or names a bundle on another origin.",
    );
    return;
  }
  if (!bundleUrl || !wasmUrl) {
    declare("failed");
    console.error(
      "fundamental: the hydration bootstrap could not find the bundle URLs it was emitted with, " +
        "so no island on this page will come to life.",
    );
    return;
  }

  // The `<leptos-children>` callback for the island currently being walked into, which is
  // how Leptos orders a parent island's children against the parent itself.
  const childrenCallbacks = [];

  // Each live island's reactive owner, by the island's element.
  //
  // Stands in for Leptos 0.9's own island disposal, and goes at that upgrade: Leptos 0.8
  // never disposes an island, so each one starts beneath an owner made here, which
  // `__disposeWithin` cleans up. Known limit: Leptos 0.8 forgets the island's view state,
  // which is not freed until the next full page load.
  const owners = new WeakMap();

  async function hydrateIsland(el, id, mod) {
    const islandFn = mod[id];
    if (!islandFn) {
      console.warn(`fundamental: the bundle exports no hydrate function for the island \`${id}\`.`);
      return;
    }
    // Remembers the owner current before the children callback below, which makes a parent
    // island's owner current and never puts the previous one back: `leave` puts this one back,
    // so the islands the walk reaches after the parent's children are not owned by it.
    const owner = new mod.FundamentalIslandOwner();
    const childrenCallback = childrenCallbacks[childrenCallbacks.length - 1];
    if (childrenCallback) childrenCallback();
    // The island's own owner is made beneath the one current now, which is a parent island's
    // when this one sits in its children: disposing the parent disposes this one too.
    owners.set(el, owner);
    owner.enter();
    try {
      const hydrating = islandFn(el);
      // An island whose hydrate returns a promise — a split bundle's lazily-loaded one — is
      // awaited here, which is what makes the walk's own promise mean *every* island is live.
      // Its owner stays current across the wait on purpose: the lazy island starts once its
      // code arrives, beneath whatever owner is current then, so leaving first would start it
      // beneath none of its own and nothing could dispose it. What else runs in that window
      // starts beneath it too.
      if (hydrating && hydrating.then) await hydrating;
    } finally {
      owner.leave();
    }
  }

  // Disposes every island in `part`, `part` itself included, innermost first: each one's
  // clean-up runs and its effects stop. An island already disposed, or a part with none, is
  // left as it is. It takes a node of the page and nothing else.
  function disposeWithin(part) {
    if (!(part instanceof Element)) {
      console.warn("fundamental: `__disposeWithin` takes an element of the page; nothing was disposed.", part);
      return;
    }
    const islands = [...part.querySelectorAll("leptos-island")];
    if (part.tagName.toLowerCase() === "leptos-island") islands.unshift(part);
    for (const el of islands.reverse()) {
      const owner = owners.get(el);
      if (!owner) continue;
      owners.delete(el);
      owner.dispose();
    }
  }

  // Walks `node`, bringing its islands to life parents before their children. Without
  // `onFailure` an island that throws stops the walk; with it, the island is handed to
  // `onFailure` with its component id and the error, and the walk goes on.
  async function traverse(node, mod, onFailure) {
    if (node.nodeType !== Node.ELEMENT_NODE) return;
    const tag = node.tagName.toLowerCase();
    if (tag === "leptos-island") {
      const id = node.getAttribute("data-component");
      if (onFailure) {
        try {
          await hydrateIsland(node, id, mod);
        } catch (error) {
          onFailure(id, error);
        }
      } else {
        await hydrateIsland(node, id, mod);
      }
      for (const child of node.children) await traverse(child, mod, onFailure);
      return;
    }
    if (tag === "leptos-children") {
      childrenCallbacks.push(node.$$on_hydrate);
      try {
        for (const child of node.children) await traverse(child, mod, onFailure);
      } finally {
        childrenCallbacks.pop();
      }
      return;
    }
    for (const child of node.children) await traverse(child, mod, onFailure);
  }

  // Says which island of a swapped part did not start. The part's other islands still do.
  const reportSwappedIn = (id, error) => {
    console.error(
      `fundamental: the island \`${id}\` did not start; the other islands of the page still do.`,
      error,
    );
  };

  // Settles once the first walk is over, however it ended. An island brought to life after the
  // page's first load waits for it, so it never runs while the first page's data is still served.
  let endFirstWalk;
  const firstWalkOver = new Promise((resolve) => {
    endFirstWalk = resolve;
  });
  // Set only once the first hydration has ended. A page whose bundle, root owner or ending
  // failed may still serve the first page's data, so an island asked for later is refused.
  let firstHydrationEnded = false;
  const refuseAfterFailure = () => {
    throw new Error(
      "fundamental: the page's first hydration did not end, so no later island is brought to " +
        "life: it could be served the first page's data.",
    );
  };

  import(bundleUrl)
    .then(async (mod) => {
      // Leptos's published escape hatch for an island that arrives after the walk — a
      // fragment inserted by the islands router, or by an island of the page's own. Kept
      // because removing it would take a documented capability away in silence.
      window.__hydrateIsland = async (el, id) => {
        await firstWalkOver;
        if (!firstHydrationEnded) refuseAfterFailure();
        return hydrateIsland(el, id, mod);
      };
      await mod.default({ module_or_path: wasmUrl });
      // The bundle's `hydrate` export: `fundamental_web::hydrate`, which establishes the
      // root reactive owner every island hydrates beneath. It must run before the walk.
      mod.hydrate();
      // A part of the page swapped in place by script brings islands this walk never saw: it is
      // walked as the body is, parents before their children, except that an island of it that
      // throws is reported by its component id and the walk goes on, so one failing island does
      // not keep the part's others dead. Published once the root owner is.
      window.__hydrateWithin = async (root) => {
        await firstWalkOver;
        if (!firstHydrationEnded) refuseAfterFailure();
        return traverse(root, mod, reportSwappedIn);
      };
      // Its counterpart, for a part of the page about to be swapped out.
      window.__disposeWithin = disposeWithin;
      try {
        await traverse(document.body, mod);
      } finally {
        // The data serialised into the page was for the islands of this walk. Leptos 0.8 never
        // ends its first hydration in islands mode, so it is ended here, also when an island of
        // the walk failed: an island brought to life from now on loads its own data, never
        // another island's. A bundle built without `fundamental_web` has no such export, and
        // its islands are left as Leptos leaves them.
        if (mod.fundamentalFirstWalkDone) mod.fundamentalFirstWalkDone();
        firstHydrationEnded = true;
        endFirstWalk();
      }
      declare("complete");
    })
    .catch((error) => {
      // A bundle that never loads left no trace at all before this: the page stayed inert,
      // every island stayed dead, and nothing said why. A swallowed error is a bug.
      declare("failed");
      console.error("fundamental: island hydration failed.", error);
      // An island asked for later stops waiting: it is brought to life only when the first
      // hydration ended, and refused when the failure came before that ending.
      endFirstWalk();
    });
})();
