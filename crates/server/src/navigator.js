// The navigator: a click on a link to another page of this app changes only the content.
//
// It fetches the page's navigation render, compares the slot keys of the page on screen with
// the answer's, outermost first, and swaps what lies below the deepest slot both share. The
// shell, everything outside that slot, keeps its nodes. Back and Forward to an entry whose
// content is not on screen show its page the same way, without adding an entry. Every click it
// does not take is the browser's, and every answer it does not expect ends in a full page load
// of the address.
//
// Each history entry it creates or first sees carries an opaque key in its state, beside what a
// page's own script stored there, and nothing else of the navigator's. An entry whose state a
// page's script set to something other than a plain object keeps that value and goes without a
// key, and the navigator says so in the console.
//
// It never patches a global, and never runs a script from fetched content: the answer is parsed
// with `DOMParser`, which marks its scripts as already started, and only its nodes are moved in.
(() => {
  const root = document.documentElement;
  root.setAttribute("data-navigation", "idle");

  // The request header that asks for a navigation render, and the response header that names
  // one (`NAVIGATE_HEADER` and `NAVIGATION_RENDER_HEADER` on the server).
  const NAVIGATE = "Fundamental-Navigate";
  const RENDER = "Fundamental-Navigation";

  // A slot is a pair of comments, `<!--slot:KEY-->` and `<!--/slot:KEY-->`, around a layout's
  // children or the page itself.
  const OPEN = "slot:";
  const CLOSE = "/slot:";

  // The name of the entry's key in a history entry's state.
  const ENTRY = "fundamental:entry";

  // What asks for a navigation: a click on a link, which adds an entry, or Back and Forward,
  // whose entry is already the current one.
  const CAUSE = Object.freeze({ LINK: "link", HISTORY: "history" });

  // Why a navigation under way is dropped, given to its `abort` and logged where it stops.
  const SUPERSEDED = "a newer navigation superseded this one";
  const RETURNED = "Back or Forward returned to the page on screen";

  // A fresh entry key: random hex, which names no address and holds no content.
  function newKey() {
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  }

  // The key of the entry on screen, which it is given now when it has none yet. What a page's
  // script stored is kept: a plain object gets the key beside its own values; a state of any
  // other kind is left as it is, and that entry goes without a key, which is logged.
  function keyEntry() {
    const state = history.state;
    if (state === null) {
      const key = newKey();
      history.replaceState({ [ENTRY]: key }, "");
      return key;
    }
    if (typeof state !== "object" || Object.getPrototypeOf(state) !== Object.prototype) {
      console.warn(
        "fundamental: the entry's state is not a plain object; it is kept, and the entry goes without a key.",
        { url: location.href, state: Array.isArray(state) ? "array" : typeof state },
      );
      return null;
    }
    if (typeof state[ENTRY] === "string") return state[ENTRY];
    const key = newKey();
    history.replaceState({ ...state, [ENTRY]: key }, "");
    return key;
  }

  // The address the content on screen belongs to, without its fragment.
  const shown = () => location.origin + location.pathname + location.search;
  let onScreen = shown();

  // The navigation under way, so a newer one supersedes it.
  let current = null;

  // The opening comments of `doc`'s slots, in document order: outermost first.
  function slots(doc) {
    const found = [];
    const walker = doc.createTreeWalker(doc.body || doc, NodeFilter.SHOW_COMMENT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (node.data.startsWith(OPEN)) found.push(node);
    }
    return found;
  }

  const keyOf = (opening) => opening.data.slice(OPEN.length);

  // The closing comment of the slot `opening` opens: its sibling, as the server writes them.
  function closingOf(opening) {
    const closing = CLOSE + keyOf(opening);
    for (let node = opening.nextSibling; node; node = node.nextSibling) {
      if (node.nodeType === Node.COMMENT_NODE && node.data === closing) return node;
    }
    return null;
  }

  // The URL a click on this event's link goes to, when the navigator takes the click; else null.
  function taken(event) {
    if (event.defaultPrevented || event.button !== 0) return null;
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return null;
    const origin = event.target instanceof Element ? event.target : null;
    const link = origin && origin.closest("a[href]");
    if (!(link instanceof HTMLAnchorElement)) return null;
    const target = link.getAttribute("target");
    if (target && target.toLowerCase() !== "_self") return null;
    if (link.hasAttribute("download") || link.relList.contains("external")) return null;
    let url;
    try {
      url = new URL(link.href, document.baseURI);
    } catch (error) {
      console.warn("fundamental: a link's address could not be read; the browser follows it.", {
        href: link.getAttribute("href"),
        error,
      });
      return null;
    }
    if (url.protocol !== "http:" && url.protocol !== "https:") return null;
    if (url.origin !== location.origin) return null;
    // Another fragment of the page on screen is the browser's to scroll to.
    if (url.hash && url.origin + url.pathname + url.search === onScreen) return null;
    return url;
  }

  // The address loaded whole, as the browser would have loaded it. Back and Forward have made
  // their entry the current one already, so it is reloaded in place, with its state, and no
  // entry is added.
  function loadWhole(url, cause) {
    if (cause === CAUSE.HISTORY) location.reload();
    else location.assign(url);
  }

  // Logs why a navigation could not swap the content, then loads the address whole. A warning,
  // not an error: the person still gets the page.
  function fallBack(url, cause, reason, detail) {
    console.warn(`fundamental: ${reason}; the page is loaded whole.`, { url: url.href, ...detail });
    loadWhole(url, cause);
  }

  // Runs the island bootstrap's hook `name` (`__disposeWithin` or `__hydrateWithin`) on each of
  // `elements` in turn, awaiting each, and logs `failure` with the element and its island's
  // component id when one throws; the others still run. A page without a bundle has no hook.
  async function each(name, elements, failure) {
    const hook = window[name];
    if (typeof hook !== "function") return;
    for (const element of elements) {
      try {
        await hook(element);
      } catch (error) {
        console.error(`fundamental: ${failure}`, {
          element,
          component: element.getAttribute("data-component"),
          error,
        });
      }
    }
  }

  // The elements between `opening` and `closing`.
  function elementsBetween(opening, closing) {
    const found = [];
    for (let node = opening.nextSibling; node && node !== closing; node = node.nextSibling) {
      if (node.nodeType === Node.ELEMENT_NODE) found.push(node);
    }
    return found;
  }

  // Disposes the islands between `opening` and `closing` while their nodes are still in the
  // page: each one's clean-up runs and its effects stop.
  function dispose(opening, closing) {
    return each(
      "__disposeWithin",
      elementsBetween(opening, closing),
      "an island leaving by navigation was not disposed.",
    );
  }

  // Swaps what lies between `opening` and its closing comment for what lies between `incoming`
  // and its closing comment in the answer, and answers the elements put in. The islands that
  // leave are disposed first; the ones that arrive are the caller's to bring to life.
  async function swap(opening, incoming) {
    const closing = closingOf(opening);
    const incomingClosing = closingOf(incoming);
    if (!closing || !incomingClosing) return null;
    await dispose(opening, closing);
    while (opening.nextSibling && opening.nextSibling !== closing) {
      opening.nextSibling.remove();
    }
    const arrived = [];
    for (let node = incoming.nextSibling; node && node !== incomingClosing; ) {
      const next = node.nextSibling;
      const adopted = document.adoptNode(node);
      closing.before(adopted);
      if (adopted.nodeType === Node.ELEMENT_NODE) arrived.push(adopted);
      node = next;
    }
    return arrived;
  }

  // Brings the islands in `arrived` to life, parents before their children, as the first load
  // does.
  function hydrate(arrived) {
    return each("__hydrateWithin", arrived, "an island that arrived by navigation did not start.");
  }

  // Brings the history in line with the page now shown, which answered from `arrivedAt`. A link
  // adds an entry, with a key of its own. Back and Forward keep theirs: only when a redirect
  // answered it from another address does the entry take that address.
  function enter(arrivedAt, cause) {
    if (cause === CAUSE.HISTORY) {
      if (arrivedAt.href !== location.href) history.replaceState(history.state, "", arrivedAt.href);
      return;
    }
    keyEntry();
    history.pushState({ [ENTRY]: newKey() }, "", arrivedAt.href);
  }

  // Shows the page at `url` in place of the content on screen. `cause` is the `CAUSE` that
  // asked for it.
  async function navigate(url, cause) {
    if (current) current.abort(SUPERSEDED);
    const navigation = new AbortController();
    current = navigation;
    let response;
    let text;
    try {
      response = await fetch(url, {
        headers: { [NAVIGATE]: "1" },
        credentials: "same-origin",
        signal: navigation.signal,
      });
      text = await response.text();
    } catch (error) {
      if (navigation.signal.aborted) {
        console.info(`fundamental: ${navigation.signal.reason}; this navigation is dropped.`, {
          url: url.href,
        });
        return;
      }
      fallBack(url, cause, "the navigation render could not be fetched", { error });
      return;
    }
    if (current !== navigation) return;
    current = null;
    const arrivedAt = new URL(response.url || url);
    if (arrivedAt.origin !== location.origin) {
      fallBack(url, cause, "the answer came from another origin", {
        answeredFrom: arrivedAt.origin,
      });
      return;
    }
    if (!response.headers.has(RENDER)) {
      fallBack(url, cause, `the answer carries no ${RENDER} header`, { status: response.status });
      return;
    }
    const answer = new DOMParser().parseFromString(text, "text/html");
    const onPage = slots(document);
    const inAnswer = slots(answer);
    let shared = -1;
    while (
      shared + 1 < onPage.length &&
      shared + 1 < inAnswer.length &&
      keyOf(onPage[shared + 1]) === keyOf(inAnswer[shared + 1])
    ) {
      shared += 1;
    }
    if (shared < 0) {
      fallBack(url, cause, "the new page shares no slot with the page on screen", {});
      return;
    }
    const arrived = await swap(onPage[shared], inAnswer[shared]);
    if (!arrived) {
      fallBack(url, cause, "the deepest shared slot has no closing comment", {
        slot: keyOf(onPage[shared]),
      });
      return;
    }
    arrivedAt.hash = url.hash;
    enter(arrivedAt, cause);
    onScreen = shown();
    document.title = answer.title;
    await hydrate(arrived);
  }

  document.addEventListener("click", (event) => {
    const url = taken(event);
    if (!url) return;
    event.preventDefault();
    navigate(url, CAUSE.LINK);
  });

  // Back and Forward to an entry whose content is not on screen show its page by its address:
  // an entry a page's script pushed is handled like any other. Back to the content on screen
  // while another page is on its way cancels that one.
  window.addEventListener("popstate", () => {
    keyEntry();
    if (shown() !== onScreen) {
      navigate(new URL(location.href), CAUSE.HISTORY);
    } else if (current) {
      current.abort(RETURNED);
      current = null;
    }
  });

  keyEntry();
})();
