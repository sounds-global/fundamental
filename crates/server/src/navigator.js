// The navigator: a click on a link to another page of this app changes only the content.
//
// A `GET` form goes the same way: its fields, the pressed button's name and value among them, are
// the query string of its action (or of the pressed button's `formaction`), exactly as the
// browser would send them, and the page at that address is shown as a link's is. A `POST` form
// (urlencoded) is sent once with `fetch`, its fields encoded as the browser encodes them, to
// its action: an answer that was redirected is shown at the address it ended on, as a new
// history entry, which a reload loads with a `GET`; an answer that was not redirected and is a
// navigation render is shown, whatever its status, at the action's address, in place of the
// entry on screen. A `POST` is never sent a second time: an answer that was redirected and
// cannot be applied is a full page load of the address it ended on, and any other answer that
// cannot be applied reloads the page on screen, with one warning in every build that names the
// status. A form the navigator leaves to the browser: one whose submit event a handler already
// cancelled, one with a `target` (its own or its pressed button's) other than `_self`, one
// whose action is on another origin or is no `http` or `https` address, one that is neither
// `GET` nor `POST` (`method="dialog"` closes its dialog), a `POST` that is not urlencoded
// (multipart, plain text), a `POST` sent before the islands are live, and one with a field the
// browser alone can send (an image button, a `dirname`). The browser's own validation comes
// first: a form with an invalid field fires no submit event, so nothing is sent. The fields
// are never logged and kept nowhere after the request.
//
// It fetches the page's navigation render, compares the slot keys of the page on screen with
// the answer's, outermost first, and swaps what lies below the deepest slot both share. The
// shell, everything outside that slot, is patched in place: a node that is in both pages stays
// the same node, and only what differs is written. An island in the shell is one unit, known by
// its component and its props: with both the same it stays the same live instance; else it is
// disposed and the answer's is brought to life in its place. The head follows the new page: its
// title, and its page values (description, canonical, alternates, social tags, structured data)
// by key; every other node of the head stays. Back and Forward to an entry whose content is not
// on screen show its page the same way, without adding an entry. Every click it does not take is
// the browser's, and every answer it does not trust ends in a full page load of the address: a
// request that fails, a 401, a server error, an answer that is no navigation render or not HTML,
// and one that ended on another origin. An answer the server sent and the navigator does not
// trust says why in one console line in development and in none outside it; a request or a read
// that fails, an answer that ended on another origin, and an answer that fits no slot of the
// page on screen, says why in one warning in every build. A not-found page, and any other client
// error that is a navigation render, is swapped in under the root layout, inside the shell.
//
// It never mixes two pages that do not belong together. A click while the islands are still
// starting (`data-hydration` reads `pending`) or failed to start (`failed`) is the browser's own
// page load. An answer that names another build of the app, is in another language or text
// direction, or whose head differs from the page's in a stylesheet or a script that can run, is
// a full page load of the address too, before anything of the page on screen is touched; in
// development each says why in one console line. A stylesheet is known by its address without
// its `v`, which the development live reload moves when it swaps a stylesheet in place.
//
// Each history entry it creates or first sees carries an opaque key in its state, beside what a
// page's own script stored there, and nothing else of the navigator's. An entry whose state a
// page's script set to something other than a plain object keeps that value and goes without a
// key, and the navigator says so in the console.
//
// It takes scroll restoration over from the browser. When an entry is left (a navigation, Back
// or Forward, the page being hidden), the positions of the window and of the elements around
// the slots that scroll on their own are remembered by the entry's key, in the tab's storage:
// keys and numbers, nothing else, for a bounded number of entries. A new page starts at the top
// of each; Back and Forward put each where the person left the entry, and so does a full page
// load of the entry (a reload, Back from another site). The positions are written at once, in
// the same task that puts the content in place, so the page is never seen at another place
// first and no smooth scrolling a page's CSS asks for animates them.
//
// A page with the same slot keys as the one on screen (a filter, a sort: the query string
// alone changed, or the link goes to the address already shown) is patched whole, its content
// as the shell is: nothing is swapped, the scroll offsets stay, focus stays where it is, and a
// control the person typed in keeps its text and its selection, as the browser keeps what a
// person changed against what a document says. When the focused element is not in the new
// page, focus goes to what took its place, else to its nearest neighbour, else to the element
// around it: never to nothing. A link to the address already shown replaces its entry; one to
// another query string adds one.
//
// A new page whose address has a `#fragment` starts at the element that fragment names by its
// id, by the browser's own scrolling, so the page's CSS (`scroll-padding`, `scroll-behavior`,
// a reduced-motion rule) decides the offset and the motion; a fragment that names no element
// leaves it at the top. A fragment is only looked up as an id, never read as a selector or
// markup. Another fragment of the page on screen is the browser's to scroll to; the navigator
// remembers where the entry left was, and Back and Forward between such entries put the page
// back where the person left each, or, with nothing remembered, at the entry's fragment.
// It moves focus into the content it puts in, as a page load starts the keyboard at the top: to
// the field that asks for it with `autofocus`, else to the new content's first heading, else to
// the element that holds the content, without scrolling. It adds no element to announce a page.
//
// It declares its state as hydration does: `data-navigation` on `<html>` reads `pending` from
// the moment a navigation starts until its answer is applied or handed to a full page load, and
// `idle` otherwise; the document gets a `fundamental:navigation` event when a navigation starts
// and when it ends, carrying the destination address, the cause (`link`, `form`, `history` or
// `code`) and, at its end, the outcome (`swap`; `patch`, for a page with the same slots as the one
// on screen, as a change of the query string alone gives; `load`; or `superseded` for one a newer
// navigation or Back to the page on screen dropped). It shows nothing itself: the page on
// screen stays in place and usable until the answer is applied.
//
// It fetches a link's page ahead when the pointer rests on a link it would take, or the link is
// touched or focused: the answer is kept in this tab's memory for about ten seconds and used by
// the next click on that link, once. Fetching ahead is bounded (one request per address, a few
// at once, none when the browser asks to save data), is no navigation (nothing on screen, in the
// history or in the state changes), and drops without a trace an answer it would not trust.
// Every page fetched ahead is dropped when any form is sent and when an island's mutation
// announces a write (the `fundamental:write` event on the document), so a page fetched before a
// write, or while signed in before signing out, is never shown after it.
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

  // The `<meta name>` that names the app's build (`BUILD_META` on the server): the
  // navigator's own, never a page value.
  const BUILD = "fundamental-build";

  // The type of a structured data block, which the browser never runs.
  const LD_JSON = "application/ld+json";

  // The media type of a page: what the navigator asks for, and the only answer it reads.
  const HTML = "text/html";

  // Whether the app is in development: the document then marks the navigator's script with
  // this attribute (`DEVELOPMENT_ATTRIBUTE` on the server).
  const DEVELOPMENT =
    document.querySelector("script[data-fundamental-development]") !== null;

  // The attributes of a head value the navigator writes, by its tag. Nothing else is copied
  // from an answer, so no handler and no other kind of link arrives with a value.
  const VALUE_ATTRIBUTES = Object.freeze({
    meta: ["name", "property", "content"],
    link: ["rel", "href", "hreflang", "type", "title", "media"],
    script: ["type"],
  });

  // What asks for a navigation: a click on a link or a `GET` form sent, which add an entry, Back
  // and Forward, whose entry is already the current one, or an island's call (`CODE`), which
  // adds an entry or replaces the current one as it asks.
  const CAUSE = Object.freeze({ LINK: "link", FORM: "form", HISTORY: "history", CODE: "code" });

  // The event an island's call sends the document, and the addresses it asked to replace the
  // current entry with: the address is told apart by its object, so the cause stays one word.
  const REQUEST = "fundamental:navigate";

  // The event an island's mutation sends on `document` once a write went through: every page
  // fetched ahead is dropped, as when a form is sent.
  const WRITE = "fundamental:write";
  const replacing = new WeakSet();

  // How a page is loaded whole when it is no address's: the page on screen, reloaded.
  const RELOAD = "reload";

  // What leaves an entry without a navigation: the page being hidden, by a reload, another
  // site, another tab or the browser closing.
  const HIDDEN = "hidden";

  // The `sessionStorage` item that keeps the remembered positions across a full page load of
  // the tab, and how many entries' positions it keeps: the oldest are dropped first.
  const STORED = "fundamental:scroll";
  const KEPT = 50;

  // An entry's key as `newKey` writes it.
  const KEY = /^[0-9a-f]{32}$/;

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

  // The key the current entry holds, without giving it one; null when it holds none.
  function entryKey() {
    const state = history.state;
    if (state === null || typeof state !== "object") return null;
    return typeof state[ENTRY] === "string" ? state[ENTRY] : null;
  }

  // The attributes of `<html>` and `<body>` the client owns: the patch never writes them.
  const CLIENT_OWNED = new Set(["data-hydration", "data-navigation"]);
  const NONE_OWNED = new Set();

  // The address the content on screen belongs to, without its fragment.
  const shown = () => location.origin + location.pathname + location.search;
  let onScreen = shown();

  // The navigation under way, so a newer one supersedes it.
  let current = null;

  // The newest navigation begun and not yet ended: the one `data-navigation` is `pending` for.
  let active = null;

  // How a navigation ends: its answer applied, handed to a full page load, or dropped for a
  // newer navigation (or Back to the page on screen).
  const OUTCOME = Object.freeze({
    SWAP: "swap",
    PATCH: "patch",
    LOAD: "load",
    SUPERSEDED: "superseded",
  });

  // Publishes the navigation state on the element and as an event, as hydration does. The
  // attribute is the race-free half; the event carries the same state beside the destination,
  // the cause and, at an end, the outcome: nothing from the answer.
  function declare(navigation, state, outcome) {
    root.setAttribute("data-navigation", state);
    const detail = { state, destination: navigation.url, cause: navigation.cause };
    if (outcome !== undefined) detail.outcome = outcome;
    document.dispatchEvent(new CustomEvent("fundamental:navigation", { detail, bubbles: true }));
  }

  // Ends `navigation` once, with `outcome`. The state goes back to `idle` unless a newer
  // navigation is under way, which keeps it `pending`.
  function finish(navigation, outcome) {
    if (navigation.ended) return;
    navigation.ended = true;
    if (active === navigation) active = null;
    declare(navigation, active ? "pending" : "idle", outcome);
  }

  // The key of the entry whose content is on screen: the entry Back or Forward leaves, which is
  // no longer the current one when `popstate` arrives.
  let entryOnScreen = null;

  // The scroll positions of each entry left, by its key, oldest first: the window's
  // `[left, top]`, and each scrolling element around the slots as `[steps, left, top]`, `steps`
  // counted up from the innermost slot.
  const positions = new Map();

  // The tab's storage, which keeps `positions` across a full page load; null when the browser
  // refuses it, and then positions live in this document's memory only.
  let storage = null;

  // Says, once, that the tab's storage is refused.
  function refused(error) {
    console.warn(
      "fundamental: the tab's storage is not available; scroll positions will not survive a reload.",
      { error },
    );
  }

  // The tab's storage, or null when the browser refuses it, which is said.
  function openStorage() {
    try {
      return window.sessionStorage;
    } catch (error) {
      refused(error);
      return null;
    }
  }

  const isNumber = (value) => typeof value === "number" && Number.isFinite(value);
  const numbers = (value, length) =>
    Array.isArray(value) && value.length === length && value.every(isNumber);

  // Whether `item` has the shape `store` writes: an entry's key, the window's two numbers, and
  // three numbers for each scrolling element.
  function isKept(item) {
    return (
      Array.isArray(item) &&
      item.length === 3 &&
      typeof item[0] === "string" &&
      KEY.test(item[0]) &&
      numbers(item[1], 2) &&
      Array.isArray(item[2]) &&
      item[2].every((element) => numbers(element, 3))
    );
  }

  // Puts in `positions` what the tab's storage keeps. What has another shape is left out, which
  // is logged: the entries it was for start at the top.
  function load() {
    if (storage === null) return;
    let kept;
    try {
      kept = JSON.parse(storage.getItem(STORED) ?? "[]");
    } catch (error) {
      console.warn("fundamental: the kept scroll positions could not be read; they are dropped.", {
        error,
      });
      return;
    }
    const items = Array.isArray(kept) ? kept : [];
    const dropped = (Array.isArray(kept) ? 0 : 1) + items.filter((item) => !isKept(item)).length;
    for (const item of items.filter(isKept)) {
      positions.set(item[0], { window: item[1], elements: item[2] });
    }
    if (dropped > 0) {
      console.warn("fundamental: kept scroll positions of another shape are dropped.", { dropped });
    }
  }

  // Writes `positions` to the tab's storage: each entry's key and numbers, nothing else. When
  // the browser refuses the write, that is said once and positions stay in memory only.
  function store() {
    if (storage === null) return;
    const kept = Array.from(positions, ([key, at]) => [key, at.window, at.elements]);
    try {
      storage.setItem(STORED, JSON.stringify(kept));
    } catch (error) {
      storage = null;
      refused(error);
    }
  }

  // The `overflow` values that let an element's content scroll.
  const SCROLLING = new Set(["auto", "scroll", "overlay"]);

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

  // Whether `element` lets its content scroll.
  function scrolls(element) {
    const style = getComputedStyle(element);
    return SCROLLING.has(style.overflowX) || SCROLLING.has(style.overflowY);
  }

  // The elements around the slots of the page on screen that scroll on their own, each with how
  // many steps up from the innermost slot it is: every element that holds the innermost slot and
  // lets its content scroll, but the root and the body, whose scroll is the window's. A content
  // pane inside a fixed shell is one; a sidebar beside the content holds no slot and is none.
  function scrollers() {
    const all = slots(document);
    const found = [];
    if (all.length === 0) return found;
    let steps = 0;
    for (
      let element = all[all.length - 1].parentElement;
      element && element !== document.body && element !== root;
      element = element.parentElement
    ) {
      if (scrolls(element)) found.push([steps, element]);
      steps += 1;
    }
    return found;
  }

  // Remembers where the window and the scrolling elements around the slots are, for the entry
  // `key` that is being left by `cause` (a `CAUSE`, or `HIDDEN`), as its newest; past `KEPT`
  // entries the oldest is dropped. An entry without a key is not remembered, which is logged:
  // Back or Forward to it later puts its page at the top.
  function remember(key, cause) {
    if (key === null) {
      console.info(
        "fundamental: the entry being left has no key; its scroll positions are not remembered.",
        { url: location.href, cause },
      );
      return;
    }
    positions.delete(key);
    positions.set(key, {
      window: [window.scrollX, window.scrollY],
      elements: scrollers().map(([steps, element]) => [steps, element.scrollLeft, element.scrollTop]),
    });
    while (positions.size > KEPT) positions.delete(positions.keys().next().value);
    store();
  }

  // Puts the window and each scrolling element around the slots where `left` holds them, at
  // once, and at the top where it holds nothing. `instant` overrides the smooth scrolling a
  // page's CSS may ask for.
  function put(left) {
    for (const [steps, element] of scrollers()) {
      const at = left?.elements.find(([held]) => held === steps);
      element.scrollTo({ left: at ? at[1] : 0, top: at ? at[2] : 0, behavior: "instant" });
    }
    const [x, y] = left ? left.window : [0, 0];
    window.scrollTo({ left: x, top: y, behavior: "instant" });
  }

  // Puts a page loaded whole where the person left its entry: after a reload, or Back or
  // Forward from another site. A page whose entry has nothing remembered (a first visit, a new
  // tab) is left where the browser put it: at the top, or at its `#fragment`. When the document
  // is still too short to reach the place (an image still to come), it is put there again once
  // the page has loaded, which is logged; a place still not reached then is warned about.
  function placeLoaded() {
    const left = entryOnScreen === null ? undefined : positions.get(entryOnScreen);
    if (left === undefined) return;
    put(left);
    const wanted = left.window;
    const reached = () => [window.scrollX, window.scrollY];
    const missed = () => window.scrollX !== wanted[0] || window.scrollY !== wanted[1];
    if (!missed()) return;
    if (document.readyState === "complete") {
      console.warn("fundamental: the page is too short to reach its remembered scroll position.", {
        entry: entryOnScreen,
        wanted,
        reached: reached(),
      });
      return;
    }
    console.info(
      "fundamental: the page is still too short for its remembered scroll position; it is put there again once loaded.",
      { entry: entryOnScreen, wanted, reached: reached() },
    );
    window.addEventListener(
      "load",
      () => {
        put(left);
        if (missed()) {
          console.warn(
            "fundamental: the page, loaded, is too short to reach its remembered scroll position.",
            { entry: entryOnScreen, wanted, reached: reached() },
          );
        }
      },
      { once: true },
    );
  }

  // The element the fragment `hash` (`#…`, or empty) names, as the browser finds it: the
  // element whose id is the fragment as written, else the one whose id is the fragment
  // percent-decoded. Only ever an id: never a selector, never markup. Null when it names none.
  // A fragment that cannot be percent-decoded is looked up only as written, which is logged.
  function indicated(hash) {
    const fragment = hash.slice(1);
    if (fragment === "") return null;
    const written = document.getElementById(fragment);
    if (written) return written;
    let decoded;
    try {
      decoded = decodeURIComponent(fragment);
    } catch (error) {
      console.info(
        "fundamental: the address's fragment cannot be percent-decoded; it is looked up only as written.",
        { url: location.href, fragment, error },
      );
      return null;
    }
    return document.getElementById(decoded);
  }

  // Scrolls to the element the fragment `hash` names, by the browser's own scrolling, with no
  // behaviour of the navigator's: the page's CSS decides the offset (`scroll-padding`) and the
  // motion (`scroll-behavior`, a reduced-motion rule). A fragment that names nothing leaves the
  // page where it is, which is logged.
  function reach(hash) {
    if (hash === "") return;
    const target = indicated(hash);
    if (target === null) {
      console.info(`fundamental: the address's fragment ${hash} names no element; the page stays where it is.`, {
        url: location.href,
      });
      return;
    }
    target.scrollIntoView();
  }

  // Puts the page just shown, whose address has the fragment `hash`, at its place: Back and
  // Forward put the window and each scrolling element around the slots where the person left
  // the entry, at once; a new page, and an entry with nothing remembered, starts at the top of
  // each, then at the element its fragment names. Back and Forward to an entry with nothing
  // remembered (it has no key, or its positions were dropped as the oldest) is logged.
  function place(cause, hash) {
    const left =
      cause === CAUSE.HISTORY && entryOnScreen !== null ? positions.get(entryOnScreen) : undefined;
    if (cause === CAUSE.HISTORY && left === undefined) {
      console.info(
        "fundamental: no scroll positions are remembered for this entry; its page starts at the top, or at its fragment.",
        { url: location.href, entry: entryOnScreen, cause },
      );
    }
    put(left);
    if (left === undefined) reach(hash);
  }

  // Puts the page on screen back where the person left the entry Back or Forward made the
  // current one, among entries of that same page: where it was remembered, else at the entry's
  // fragment, else where it is. With nothing remembered, which is logged with why: the entry
  // has no key, or the tab holds no positions for its key (they were dropped as the oldest, or
  // the tab's storage was refused before a reload).
  function restore() {
    const left = entryOnScreen !== null ? positions.get(entryOnScreen) : undefined;
    if (left !== undefined) {
      put(left);
      return;
    }
    console.info(
      "fundamental: no scroll positions are remembered for this entry; the page goes to its fragment, or stays where it is.",
      {
        url: location.href,
        entry: entryOnScreen,
        why: entryOnScreen === null ? "the entry has no key" : "no positions are held for its key",
        cause: CAUSE.HISTORY,
      },
    );
    reach(location.hash);
  }

  // The closing comment of the slot `opening` opens: its sibling, as the server writes them.
  function closingOf(opening) {
    const closing = CLOSE + keyOf(opening);
    for (let node = opening.nextSibling; node; node = node.nextSibling) {
      if (node.nodeType === Node.COMMENT_NODE && node.data === closing) return node;
    }
    return null;
  }

  // Whether `url` is another fragment of the page on screen, the browser's to scroll to.
  const onThisPage = (url) => url.hash !== "" && url.origin + url.pathname + url.search === onScreen;

  // The URL a click on this event's link goes to, when the navigator takes the click or the
  // link goes to a fragment of the page on screen; else null.
  function taken(event) {
    if (event.defaultPrevented || event.button !== 0) return null;
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return null;
    const link = linkAt(event.target);
    return link ? addressOf(link, true) : null;
  }

  // The link `node` is, or lies in, when it is a link at all; else null.
  function linkAt(node) {
    const origin = node instanceof Element ? node : null;
    const link = origin && origin.closest("a[href]");
    return link instanceof HTMLAnchorElement ? link : null;
  }

  // The URL of `link` when the navigator takes it, whoever asks: not one the browser keeps (a
  // new tab, a download, an external link, another origin or scheme). `warn` says an address
  // that cannot be read: a click says so once, hovering a link does not.
  function addressOf(link, warn) {
    const target = link.getAttribute("target");
    if (target && target.toLowerCase() !== "_self") return null;
    if (link.hasAttribute("download") || link.relList.contains("external")) return null;
    let url;
    try {
      url = new URL(link.href, document.baseURI);
    } catch (error) {
      if (warn) {
        console.warn("fundamental: a link's address could not be read; the browser follows it.", {
          href: link.getAttribute("href"),
          error,
        });
      }
      return null;
    }
    if (url.protocol !== "http:" && url.protocol !== "https:") return null;
    if (url.origin !== location.origin) return null;
    return url;
  }

  // What the form `form` sends when `submitter` sends it (null when it is sent by Enter in a
  // field and has no button), as `{ url, post }`, or null when the form is the browser's. For a
  // `GET` form `url` is the action with the fields as its query string, as the browser encodes
  // them, and `post` is null. For a `POST` form (urlencoded, never multipart or plain text)
  // `url` is the action as written and `post` is `{ body }`, the fields as the browser encodes
  // them. The fields are read here, sent once and kept nowhere.
  function sendsTo(form, submitter) {
    const attribute = (name) => (submitter && submitter.getAttribute(name)) ?? null;
    const method = attribute("formmethod") !== null ? submitter.formMethod : form.method;
    if (method !== "get" && method !== "post") return null;
    if (method === "post") {
      const type = attribute("formenctype") !== null ? submitter.formEnctype : form.enctype;
      if (type !== "application/x-www-form-urlencoded") return null;
    }
    const target = attribute("formtarget") ?? form.getAttribute("target");
    if (target && target.toLowerCase() !== "_self") return null;
    if (submitter instanceof HTMLInputElement && submitter.type === "image") return null;
    if (form.querySelector("[dirname]") !== null) return null;
    let url;
    try {
      const action = attribute("formaction") !== null ? submitter.formAction : form.action;
      url = new URL(action, document.baseURI);
    } catch (error) {
      console.warn("fundamental: a form's action could not be read; the browser sends it.", {
        action: form.getAttribute("action"),
        error,
      });
      return null;
    }
    if (url.protocol !== "http:" && url.protocol !== "https:") return null;
    if (url.origin !== location.origin) return null;
    // The browser's own encoding of a form's entries: newlines as CRLF, a file as its name, and
    // `application/x-www-form-urlencoded` for the rest, which `URLSearchParams` writes.
    const newlines = (text) => text.replace(/\r\n|\r|\n/g, "\r\n");
    const fields = new URLSearchParams();
    for (const [name, value] of new FormData(form, submitter ?? undefined)) {
      fields.append(newlines(name), newlines(typeof value === "string" ? value : value.name));
    }
    if (method === "post") return { url, post: { body: fields } };
    url.search = fields.toString();
    return { url, post: null };
  }

  // What a form sent takes the navigator to (`sendsTo` answers it), or null when it is the
  // browser's: a submit event a handler already cancelled, and every form `sendsTo` leaves to
  // the browser.
  function sent(event) {
    if (event.defaultPrevented) return null;
    const form = event.target;
    if (!(form instanceof HTMLFormElement)) return null;
    return sendsTo(form, event.submitter);
  }

  // The address loaded whole, as the browser would have loaded it. Back and Forward have made
  // their entry the current one already, so it is reloaded in place, with its state, and no
  // entry is added.
  // The page on screen is reloaded, rather than an address loaded, when `cause` is `RELOAD`:
  // a `POST` that was not redirected has no address to load, and is never sent again.
  function loadWhole(url, cause) {
    if (cause === CAUSE.HISTORY || cause === RELOAD) location.reload();
    else if (replacing.has(url)) location.replace(url);
    else location.assign(url);
  }

  // Where a navigation that cannot be applied ends, as `[address, how]` for `fallBack` and
  // `handOver`. A link, a `GET` form and a history entry load the address. A `POST` is never
  // sent twice: when it was redirected the address it ended on is loaded (a `GET`), else the
  // page on screen is reloaded. `reached` is what `requestRender` knows of an answer that came.
  function landing(url, cause, post, reached) {
    if (!post) return [url, cause];
    if (reached && reached.redirected) return [reached.arrivedAt, cause];
    return [new URL(location.href), RELOAD];
  }

  // The line a `POST`'s answer that cannot be applied says, with the status it had.
  function withStatus(reason, status) {
    return `${reason}; its status is ${status}`;
  }

  // Says in one console line why a navigation could not swap the content, then loads the
  // address whole. A warning, not an error: the person still gets the page.
  function fallBack(url, cause, reason, detail) {
    console.warn(`fundamental: ${reason}; the page is loaded whole.`, { url: url.href, ...detail });
    loadWhole(url, cause);
  }

  // Loads the address whole after an answer `distrust` refused: an answer the server meant to
  // send, which the page load shows as the server wrote it. In development one console line
  // says why; outside development none is written.
  function handOver(url, cause, reason, detail) {
    if (DEVELOPMENT) fallBack(url, cause, reason, detail);
    else loadWhole(url, cause);
  }

  // Why the answer `response`, which the server of this origin sent, is not one to swap in, with
  // what to log beside it; or null when it is. Only the answer's status and headers are read,
  // never its body. A not-found page and any other client error that is a navigation render are
  // trusted: they are swapped in under the root layout, inside the shell.
  // The answer to a `POST` that was not redirected is the form's own: it is applied whatever its
  // status, when it is a navigation render, since the form cannot be sent again to see another.
  function distrust(response, post) {
    const status = response.status;
    if (!post || response.redirected) {
      if (status === 401) return ["the answer is a 401: the page asks for a signed-in reader", { status }];
      if (status >= 500) return ["the answer is a server error", { status }];
    }
    if (!response.headers.has(RENDER)) return [`the answer carries no ${RENDER} header`, { status }];
    const type = (response.headers.get("content-type") ?? "").split(";")[0].trim().toLowerCase();
    if (type !== HTML) return ["the answer is not HTML", { contentType: type }];
    return null;
  }

  // The name of the build a document names in its head, or null when it names none.
  function buildOf(doc) {
    const meta = doc.head?.querySelector(`meta[name="${BUILD}"]`);
    return meta ? meta.getAttribute("content") : null;
  }

  // A document's language or text direction, as its `<html>` writes it: trimmed, in lower case,
  // and empty when it writes none.
  const markOf = (doc, name) =>
    (doc.documentElement.getAttribute(name) ?? "").trim().toLowerCase();

  // Whether a script of this `type` can run, or shapes how others do: a classic or a module
  // script, or an import map. A data block (structured data, any other type) never runs.
  function runs(type) {
    return (
      type === "" ||
      type === "module" ||
      type === "importmap" ||
      /^(application|text)\/(x-)?(java|ecma)script$/.test(type)
    );
  }

  // What a head holds that decides how a page looks or behaves, one text each, sorted: every
  // stylesheet by its address, without the `v` the development live reload moves when it swaps a
  // stylesheet in place, and every script that can run by its address, or its text when it is
  // inline. A page value (description, canonical link, ...) is no part of it: the head follows
  // those. Two heads that hold the same list are one head to the person.
  function behaviour(head) {
    const found = [];
    for (const element of head.children) {
      if (element.localName === "link") {
        const rel = (element.getAttribute("rel") ?? "").toLowerCase().split(/\s+/);
        if (!rel.includes("stylesheet") || !element.hasAttribute("href")) continue;
        const address = new URL(element.getAttribute("href"), document.baseURI);
        address.searchParams.delete("v");
        found.push(`stylesheet ${address.pathname}${address.search} ${element.getAttribute("media") ?? ""}`);
      } else if (element.localName === "style") {
        found.push(`style ${element.textContent}`);
      } else if (element.localName === "script") {
        const type = (element.getAttribute("type") ?? "").trim().toLowerCase();
        if (!runs(type)) continue;
        found.push(
          element.hasAttribute("src")
            ? `script ${new URL(element.getAttribute("src"), document.baseURI).href}`
            : `inline ${type} ${element.textContent}`,
        );
      }
    }
    return found.sort();
  }

  // Why the page on screen and the answer `answer`, a document, are two pages not to mix, with
  // what to log beside it; or null when they are not: the two name another build of the app, or
  // another language, or another text direction, or heads that differ in a stylesheet or in a
  // script that can run. Each is a page load, never a patch: nothing of the old page is kept
  // beside the new one. A page that names no build (an app's own document) is not compared by
  // build.
  function mixes(answer) {
    const onPage = buildOf(document);
    const inAnswer = buildOf(answer);
    if (onPage !== null && inAnswer !== null && onPage !== inAnswer) {
      return ["the answer is from another build of the app", { onPage, inAnswer }];
    }
    for (const [name, what] of [
      ["lang", "language"],
      ["dir", "text direction"],
    ]) {
      const here = markOf(document, name);
      const there = markOf(answer, name);
      if (here !== there) {
        return [`the answer is in another ${what}`, { onPage: here, inAnswer: there }];
      }
    }
    if (!answer.head || !document.head) return null;
    const kept = behaviour(document.head);
    const wanted = behaviour(answer.head);
    if (kept.length === wanted.length && kept.every((item, index) => item === wanted[index])) {
      return null;
    }
    return [
      "the answer's head differs in a stylesheet or a script",
      {
        onlyOnPage: kept.filter((item) => !wanted.includes(item)),
        onlyInAnswer: wanted.filter((item) => !kept.includes(item)),
      },
    ];
  }

  // Whether `navigation` was dropped for a newer one or by Back and Forward, which is logged.
  function dropped(navigation, url) {
    if (!navigation.signal.aborted) return false;
    console.info(`fundamental: ${navigation.signal.reason}; this navigation is dropped.`, {
      url: url.href,
    });
    return true;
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

  const isElement = (node, name) =>
    node.nodeType === Node.ELEMENT_NODE && node.localName === name;

  // What a node of the page must share with a node of the answer to be kept for it: its kind;
  // for an element its tag, its id and, for an island, its component and its props; for a
  // slot's comment its text. An island with the same component and props is one unit: it is
  // kept, and only the children the server rendered into it are patched (see `patchNode`). One
  // the answer gives other props, or another component, is another node: the page's is
  // disposed, and the answer's is copied in and brought to life, so it never shows stale props.
  function identity(node) {
    switch (node.nodeType) {
      case Node.ELEMENT_NODE: {
        const island = isElement(node, "leptos-island")
          ? `${node.getAttribute("data-component")}(${node.getAttribute("data-props") ?? ""})`
          : "";
        return `<${node.localName}#${node.id}@${island}`;
      }
      case Node.COMMENT_NODE:
        return node.data.startsWith(OPEN) || node.data.startsWith(CLOSE) ? `#${node.data}` : "#comment";
      default:
        return `#${node.nodeType}`;
    }
  }

  // The children of `parent` the patch compares, in order: every one but a script, which is
  // never added, written or removed, and with what lies inside the slot `held` opens left out,
  // as that part is swapped, not patched.
  function childrenOf(parent, held) {
    const children = [];
    for (let node = parent.firstChild; node; node = node.nextSibling) {
      if (isElement(node, "script")) continue;
      children.push(node);
      if (node === held) {
        const closing = closingOf(node);
        if (!closing) break;
        children.push(closing);
        node = closing;
      }
    }
    return children;
  }

  // Writes onto `node` the attributes `source` has, and removes those it lacks, but for `owned`.
  // Only an attribute whose value differs is written.
  function patchAttributes(node, source, owned) {
    for (const { name } of [...node.attributes]) {
      if (!owned.has(name) && !source.hasAttribute(name)) node.removeAttribute(name);
    }
    for (const { name, value } of source.attributes) {
      if (!owned.has(name) && node.getAttribute(name) !== value) node.setAttribute(name, value);
    }
  }

  // Takes `node` off the page, its islands disposed first. A page without a bundle has no
  // island alive to dispose.
  function discard(node) {
    if (node.nodeType === Node.ELEMENT_NODE && typeof window.__disposeWithin === "function") {
      window.__disposeWithin(node);
    }
    node.remove();
  }

  // A copy of the answer's `node` for the page, with no script in it.
  function copyOf(node) {
    const copy = document.importNode(node, true);
    if (copy.nodeType === Node.ELEMENT_NODE) {
      for (const script of copy.querySelectorAll("script")) script.remove();
    }
    return copy;
  }

  // Brings the page's `node` in line with the answer's `source`, which has the same identity:
  // a text or a comment gets the answer's text when it differs; an element its attributes and
  // its children. An island keeps its own nodes, and only the children the server rendered
  // into it are patched.
  function patchNode(node, source, held, arrived) {
    if (node.nodeType === Node.TEXT_NODE || node.nodeType === Node.COMMENT_NODE) {
      if (node.data !== source.data) node.data = source.data;
      return;
    }
    if (node.nodeType !== Node.ELEMENT_NODE) return;
    if (isElement(node, "leptos-island")) {
      patchIslandChildren(node, source, held, arrived);
      return;
    }
    patchAttributes(node, source, NONE_OWNED);
    patchChildren(node, source, held, arrived);
  }

  // The `<leptos-children>` elements of `island`, in order: where Leptos puts the children the
  // server rendered into an island. An island inside it has its own, which are left out.
  function childrenParts(island) {
    const parts = [];
    const walk = (parent) => {
      for (const child of parent.children) {
        if (isElement(child, "leptos-children")) parts.push(child);
        else if (!isElement(child, "leptos-island")) walk(child);
      }
    };
    walk(island);
    return parts;
  }

  // Patches the children the server rendered into the kept `island` to the answer's, like any
  // other content, and leaves the nodes the island renders itself, which hold its state, as they
  // are. An island that shows another number of children parts than the answer's has hidden or
  // shown them itself: then no part can be told for which, none is written, as it is the
  // island's to say where they go, and the navigator says so in the console.
  function patchIslandChildren(island, source, held, arrived) {
    const onPage = childrenParts(island);
    const inAnswer = childrenParts(source);
    if (onPage.length !== inAnswer.length) {
      console.info(
        "fundamental: a kept island shows another number of children parts than the new page's; its children are left as they are.",
        {
          component: island.getAttribute("data-component"),
          onPage: onPage.length,
          inAnswer: inAnswer.length,
        },
      );
      return;
    }
    onPage.forEach((part, index) => patchChildren(part, inAnswer[index], held, arrived));
  }

  // Whether `a` and `b` hold the same content: the same identity and, for an element, the same
  // link target and children that hold the same content in turn. Its other attributes are left
  // out, as they say how the node shows (the active link's `aria-current`, a class) and the
  // patch writes them: a link stays the same link when it stops being the active one.
  function alike(a, b) {
    if (!sameKey(a, b)) return false;
    if (a.nodeType !== Node.ELEMENT_NODE) return a.isEqualNode(b);
    const inA = childrenOf(a, null);
    const inB = childrenOf(b, null);
    return inA.length === inB.length && inA.every((child, index) => alike(child, inB[index]));
  }

  // Whether `a` and `b` are the same item of the shell whatever text the patch rewrites in them:
  // the same identity and, for an element, the same link target. A link whose count changes is
  // still the same link.
  const sameKey = (a, b) =>
    identity(a) === identity(b) &&
    (a.nodeType !== Node.ELEMENT_NODE || a.getAttribute("href") === b.getAttribute("href"));

  // How closely `a` matches `b`: 2 when they hold the same content, 1 when they are the same
  // item with other content, 0 otherwise. The content only breaks a tie between items with the
  // same key, such as two links to one address.
  function rank(a, b) {
    if (!sameKey(a, b)) return 0;
    return alike(a, b) ? 2 : 1;
  }

  // The closest a node in `nodes` from `from` on matches `node`.
  function bestAfter(node, nodes, from) {
    let best = 0;
    for (let index = from; index < nodes.length && best < 2; index += 1) {
      best = Math.max(best, rank(node, nodes[index]));
    }
    return best;
  }

  // Brings the children of the page's `parent` in line with those of the answer's `source`, in
  // order. A child of the page is kept for the next child of the answer with its identity, unless
  // a closer match tells them apart (see `rank`): a page child a later child of the answer
  // matches more closely is kept for that one, and one that matches this child less closely
  // than a later page child does makes way for it. So among siblings of one tag the same item
  // in both pages (the same link target) stays the same node, even where its text, a count, or
  // an attribute such as `aria-current` changes. A child of the page that no later child of the
  // answer has is removed; a child of the answer the page has no node for is copied in at its
  // place, and its elements are added to `arrived`.
  function patchChildren(parent, source, held, arrived) {
    const kept = childrenOf(parent, held.page);
    const wanted = childrenOf(source, held.answer);
    const ahead = new Map();
    for (const node of wanted) {
      const key = identity(node);
      ahead.set(key, (ahead.get(key) || 0) + 1);
    }
    let at = 0;
    let last = null;
    // Whether the page's `candidate`, of `node`'s identity, is removed to keep a later page
    // child for `node`, the answer's child at `index`.
    const makesWay = (candidate, node, index) => {
      const here = rank(candidate, node);
      return (
        bestAfter(candidate, wanted, index + 1) <= here && here < bestAfter(node, kept, at + 1)
      );
    };
    // Whether the page's `candidate`, of `node`'s identity, is kept for `node`, the answer's
    // child at `index`: no later child of the answer matches it more closely.
    const keptFor = (candidate, node, index) =>
      rank(candidate, node) >= bestAfter(candidate, wanted, index + 1);
    for (const [index, node] of wanted.entries()) {
      const key = identity(node);
      while (
        at < kept.length &&
        (identity(kept[at]) === key
          ? makesWay(kept[at], node, index)
          : !ahead.get(identity(kept[at])))
      ) {
        discard(kept[at]);
        at += 1;
      }
      ahead.set(key, ahead.get(key) - 1);
      if (
        at < kept.length &&
        identity(kept[at]) === key &&
        keptFor(kept[at], node, index)
      ) {
        patchNode(kept[at], node, held, arrived);
        last = kept[at];
        at += 1;
        continue;
      }
      const copy = copyOf(node);
      if (at < kept.length) kept[at].before(copy);
      else if (last) last.after(copy);
      else parent.prepend(copy);
      if (copy.nodeType === Node.ELEMENT_NODE) arrived.push(copy);
      last = copy;
    }
    for (; at < kept.length; at += 1) discard(kept[at]);
  }

  // Patches the page's shell in place to the answer's: the attributes of `<html>` and `<body>`
  // but the client's own, and everything in the body outside the shared slot, whose openings in
  // the page and in the answer `held` names. Answers the elements copied in.
  function patchShell(answer, held) {
    const arrived = [];
    patchAttributes(document.documentElement, answer.documentElement, CLIENT_OWNED);
    patchAttributes(document.body, answer.body, CLIENT_OWNED);
    patchChildren(document.body, answer.body, held, arrived);
    return arrived;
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

  // Moves focus into the content just put in, as a page load starts the keyboard at the top of
  // the document: to the element there that asks for it with `autofocus`; else to the content's
  // first `h1`; else to `holder`, the element that holds the content. The heading and the
  // holder are made focusable with `tabindex="-1"`, which keeps them out of the Tab order, so
  // the next Tab reaches what follows in the content, not the shell. Focus moves without
  // scrolling: the page stays where `place` put it. Focus on the new heading is what tells a
  // screen reader the page changed; nothing is added to the page to announce it. Each fallback
  // (an `autofocus` that cannot take focus, content without an `h1`, a target that does not
  // take focus) is logged with the address and where focus went.
  function focusArrived(holder, arrived) {
    const first = (selector) => {
      for (const element of arrived) {
        const found = element.matches(selector) ? element : element.querySelector(selector);
        if (found) return found;
      }
      return null;
    };
    const asking = first("[autofocus]");
    if (asking) {
      asking.focus({ preventScroll: true });
      if (document.activeElement === asking) return;
    }
    const heading = first("h1");
    const target = heading ?? holder;
    const goesTo = heading ? "heading" : "holder";
    if (asking) {
      console.info(
        `fundamental: the element with autofocus cannot take focus; focus goes to the ${goesTo}.`,
        { url: location.href, element: asking.localName, target: target.localName },
      );
    } else if (!heading) {
      console.info(
        "fundamental: the new content has no h1; focus goes to the holder.",
        { url: location.href, target: target.localName },
      );
    }
    if (!target.hasAttribute("tabindex")) target.setAttribute("tabindex", "-1");
    target.focus({ preventScroll: true });
    if (document.activeElement !== target) {
      console.info(
        `fundamental: the ${goesTo} did not take focus; focus stays where it was.`,
        { url: location.href, target: target.localName, focused: document.activeElement?.localName },
      );
    }
  }

  // Brings the islands in `arrived` to life, parents before their children, as the first load
  // does.
  function hydrate(arrived) {
    return each("__hydrateWithin", arrived, "an island that arrived by navigation did not start.");
  }

  // What kind of page value `element` of a head is, or null when it is none: a meta tag on
  // `property` (Open Graph), a named meta tag, the canonical link, an alternate link, or a
  // structured data block. Every named meta tag but the viewport and the build's name is a page
  // value, not only the description and Twitter's tags: a page writes any of them
  // (`PageContext::add_meta`), and one left from the page before (`robots`, `theme-color`) would
  // describe a page no longer shown. The character set, the viewport, the build's name,
  // stylesheets and every script that can run are no page value.
  function valueKind(element) {
    const attribute = (name) => (element.getAttribute(name) ?? "").trim().toLowerCase();
    switch (element.localName) {
      case "meta": {
        if (element.hasAttribute("property")) return `property:${attribute("property")}`;
        if (!element.hasAttribute("name")) return null;
        const name = attribute("name");
        return name === "viewport" || name === BUILD ? null : `name:${name}`;
      }
      case "link": {
        const rel = attribute("rel");
        if (rel === "canonical") return "canonical";
        if (rel === "alternate") return `alternate:${attribute("hreflang")}:${attribute("type")}`;
        return null;
      }
      case "script":
        return attribute("type") === LD_JSON ? "structured-data" : null;
      default:
        return null;
    }
  }

  // The page values of `head`, in order, each with its key: its kind and how many of that kind
  // come before it, so a kind a page writes twice (`og:locale:alternate`) keeps both.
  function headValues(head) {
    const counted = new Map();
    const values = [];
    for (const element of head.children) {
      const kind = valueKind(element);
      if (kind === null) continue;
      const before = counted.get(kind) ?? 0;
      counted.set(kind, before + 1);
      values.push([`${kind}#${before}`, element]);
    }
    return values;
  }

  // Writes onto `element` the value `incoming` holds: its attributes the navigator writes, and
  // a data block's text. Each is set as an attribute or as text, never parsed as markup.
  function align(element, incoming) {
    for (const name of VALUE_ATTRIBUTES[element.localName]) {
      const value = incoming.getAttribute(name);
      if (value === null) element.removeAttribute(name);
      else if (element.getAttribute(name) !== value) element.setAttribute(name, value);
    }
    if (element.localName === "script" && element.textContent !== incoming.textContent) {
      element.textContent = incoming.textContent;
    }
  }

  // A new element of this document holding the value `incoming` holds. A structured data block
  // gets its type before it is put in, so it is a data block from the start and never runs.
  function headValue(incoming) {
    const element = document.createElement(incoming.localName);
    align(element, incoming);
    return element;
  }

  // Brings the head in line with `answer`'s: the title is replaced when it differs, and each
  // page value is matched by its key. A value in both is the same node with the answer's value;
  // a value only the page on screen has is removed; one only the answer has is put in, beside
  // the others. Every other node of the head stays as it is.
  function followHead(answer) {
    if (document.title !== answer.title) document.title = answer.title;
    const head = document.head;
    if (!head || !answer.head) {
      console.warn(
        "fundamental: a head to compare is missing; the head keeps the previous page's values.",
        { url: location.href, onPage: Boolean(head), inAnswer: Boolean(answer.head) },
      );
      return;
    }
    const onPage = new Map(headValues(head));
    let previous = head.querySelector("title");
    for (const [key, incoming] of headValues(answer.head)) {
      let element = onPage.get(key);
      if (element) {
        onPage.delete(key);
        align(element, incoming);
      } else {
        element = headValue(incoming);
        if (previous) previous.after(element);
        else head.append(element);
      }
      previous = element;
    }
    for (const element of onPage.values()) element.remove();
  }

  // Brings the history in line with the page now shown, which answered from `arrivedAt`. A link
  // adds an entry, with a key of its own. Back and Forward keep theirs: only when a redirect
  // answered it from another address does the entry take that address.
  function enter(arrivedAt, cause, replace, inPlace) {
    if (cause === CAUSE.HISTORY) {
      if (arrivedAt.href !== location.href) history.replaceState(history.state, "", arrivedAt.href);
      return;
    }
    if (replace) {
      history.replaceState({ [ENTRY]: newKey() }, "", arrivedAt.href);
      return;
    }
    // A link to the address on screen is no new step: its entry stays, with its key. Nor is the
    // answer of a `POST` that was not redirected, which a browser shows in place of the page.
    if (inPlace || arrivedAt.origin + arrivedAt.pathname + arrivedAt.search === onScreen) {
      keyEntry();
      history.replaceState(history.state, "", arrivedAt.href);
      return;
    }
    keyEntry();
    history.pushState({ [ENTRY]: newKey() }, "", arrivedAt.href);
  }

  // The focusable elements the patch looks for when the focused one is gone.
  const FOCUSABLE =
    "a[href], button:not([disabled]), input:not([disabled]):not([type=hidden]), select:not([disabled]), textarea:not([disabled]), [tabindex], [contenteditable]";

  // What a patch needs to know of the focused element to give focus back when it is gone: each
  // ancestor up to the body with the elements beside it. Null when nothing inside the page has
  // focus.
  function focusTrail() {
    const focused = document.activeElement;
    if (!focused || focused === document.body || focused === root) return null;
    const trail = [];
    for (let node = focused; node && node !== root; node = node.parentElement) {
      trail.push({
        node,
        before: node.previousElementSibling,
        after: node.nextElementSibling,
      });
    }
    return trail;
  }

  // The first element at or inside `candidate` that can take focus, else null.
  function focusableIn(candidate) {
    if (!candidate || !candidate.isConnected) return null;
    if (candidate.matches(FOCUSABLE)) return candidate;
    return candidate.querySelector(FOCUSABLE);
  }

  // After a patch, gives focus back when the element that had it is gone: to what took its
  // place, else to the neighbour before it or after it, else to the nearest ancestor the page
  // kept, made focusable like the holder of a swap. Focus never goes to nothing, and never moves
  // the page.
  function keepFocus(trail) {
    if (trail === null || trail[0].node.isConnected) return;
    const at = trail.findIndex((step) => step.node.isConnected);
    if (at < 0) return;
    const holder = trail[at].node;
    const gone = at > 0 ? trail[at - 1] : null;
    const beside = (element) => (element && element.parentElement === holder ? element : null);
    const before = gone && beside(gone.before);
    const placed = before ? before.nextElementSibling : holder.firstElementChild;
    const candidates = [placed, before, gone && beside(gone.after)];
    for (const candidate of candidates) {
      const target = focusableIn(candidate);
      if (target) {
        target.focus({ preventScroll: true });
        if (document.activeElement === target) return;
      }
    }
    if (!holder.hasAttribute("tabindex")) holder.setAttribute("tabindex", "-1");
    holder.focus({ preventScroll: true });
  }

  // Patches the page on screen to `answer`, a page with the same slots: the shell and the
  // content alike, in place. Nothing is swapped, the scroll stays, and so does focus. Answers
  // the elements copied in, for the caller to bring to life.
  function patchPage(answer) {
    const trail = focusTrail();
    const arrived = patchShell(answer, { page: null, answer: null });
    keepFocus(trail);
    return arrived;
  }

  // Shows the page at `url` in place of the content on screen, and declares it. `cause` is the
  // `CAUSE` that asked for it. However `run` ends, the navigation ends with it: the state is
  // never left on `pending`.
  async function navigate(url, cause, post = null) {
    const older = current;
    const navigation = new AbortController();
    navigation.url = url.href;
    navigation.cause = cause;
    navigation.post = post;
    navigation.ended = false;
    current = navigation;
    active = navigation;
    if (older) {
      older.abort(SUPERSEDED);
      finish(older, OUTCOME.SUPERSEDED);
    }
    declare(navigation, "pending");
    let outcome;
    try {
      outcome = await run(url, cause, navigation);
    } catch (error) {
      if (navigation.signal.aborted) {
        outcome = OUTCOME.SUPERSEDED;
      } else {
        if (current === navigation) current = null;
        console.error("fundamental: a navigation failed; the page is loaded whole.", {
          url: url.href,
          error,
        });
        loadWhole(...landing(url, cause, post, null));
        outcome = OUTCOME.LOAD;
      }
    }
    finish(navigation, outcome);
  }

  // Fetches and applies the page at `url` for `navigation`; answers its `OUTCOME`.
  async function run(url, cause, navigation) {
    // The page fetched ahead for this address, when a link's click finds one: it stands in for
    // the request, and an answer fetched ahead that could not be trusted is no answer here.
    const early = cause === CAUSE.LINK ? await heldAhead(url) : null;
    if (current !== navigation) return OUTCOME.SUPERSEDED;
    const asked = early ? { answer: early } : await ask(url, cause, navigation);
    if (!asked.answer) return asked.outcome;
    if (current !== navigation) return OUTCOME.SUPERSEDED;
    current = null;
    return show(url, cause, asked.answer, navigation.post);
  }

  // Asks the server for the page at `url`, as `navigation` and no other: answers `{ answer }`
  // (`{ text, arrivedAt }`) when it is one to swap in. Else `{ outcome }`: the navigation was
  // dropped (`superseded`), or the address is loaded whole (`load`), which is said.
  async function ask(url, cause, navigation) {
    const post = navigation.post;
    const result = await requestRender(url, navigation.signal, post);
    // A `POST` the browser would have shown as it answered says why in every build when it is
    // not applied, with the status, as it is sent once and never again.
    const own = post && !result.reached?.redirected;
    const status = result.reached ? { status: result.reached.status } : {};
    // The status is in the line's text too, which is all a reader of the console is sure to see.
    const said = (reason) => (own && result.reached ? withStatus(reason, status.status) : reason);
    if (result.failure) {
      if (dropped(navigation, url)) return { outcome: OUTCOME.SUPERSEDED };
      if (current === navigation) current = null;
      fallBack(...landing(url, cause, post, result.reached), said(result.failure), {
        ...status,
        error: result.error,
      });
      return { outcome: OUTCOME.LOAD };
    }
    if (current !== navigation) return { outcome: OUTCOME.SUPERSEDED };
    if (result.foreign) {
      current = null;
      fallBack(...landing(url, cause, post, result.reached), said("the answer came from another origin"), {
        ...status,
        answeredFrom: result.foreign,
      });
      return { outcome: OUTCOME.LOAD };
    }
    if (result.distrusted) {
      current = null;
      const [reason, detail] = result.distrusted;
      if (own) fallBack(...landing(url, cause, post, result.reached), said(reason), { ...status, ...detail });
      else handOver(...landing(url, cause, post, result.reached), reason, detail);
      return { outcome: OUTCOME.LOAD };
    }
    return { answer: result.answer };
  }

  // Makes the request for the navigation render of `url`, which `ask` and `fetchAhead` share so
  // that what is asked, and what is trusted, is decided in one place. It answers one of:
  // `{ failure, error }` (the request or the reading of the answer failed, `failure` saying
  // which), `{ foreign }` (the origin the answer came from, which is not this one),
  // `{ distrusted }` (what `distrust` says), or `{ answer }` (`{ text, arrivedAt }`).
  //
  // `post` is null for a `GET`, else `{ body }`, the fields of a form sent with `POST`. Whatever
  // the answer, a `reached` says where and how it came: `{ arrivedAt, redirected, status }`.
  async function requestRender(url, signal, post = null) {
    // Only this origin is asked: a redirect to another one fails the request rather than send it
    // there, and the address clicked is then loaded whole, where the browser follows it.
    let response;
    try {
      response = await fetch(url, {
        ...(post ? { method: "POST", body: post.body } : {}),
        headers: { [NAVIGATE]: "1", Accept: HTML },
        credentials: "same-origin",
        mode: "same-origin",
        signal,
      });
    } catch (error) {
      return {
        failure:
          "the navigation render could not be fetched: the request failed, or was redirected to another origin",
        error,
      };
    }
    const arrivedAt = new URL(response.url || url);
    const reached = { arrivedAt, redirected: response.redirected, status: response.status };
    // The request's same-origin mode already fails a redirect to another origin before any
    // answer exists. This check stays as a second guard, so no change to how the request is
    // made can ever let a foreign answer be read into the shell. It is checked before anything
    // of the answer is read, and it is no answer the server meant to send: it warns in every
    // build.
    if (arrivedAt.origin !== location.origin) return { foreign: arrivedAt.origin, reached };
    const distrusted = distrust(response, post);
    if (distrusted) return { distrusted, reached };
    try {
      return { answer: { text: await response.text(), ...reached }, reached };
    } catch (error) {
      return { failure: "the navigation render could not be read", error, reached };
    }
  }

  // Shows the answer `text`, which the server sent for `url` and ended at `arrivedAt`, in place
  // of the content on screen. `cause` is the `CAUSE` that asked for it. Answers its `OUTCOME`.
  //
  // `post` is what a form sent with `POST` is (`{ body }`), else null. Its answer is the one
  // thing to show: what cannot be applied is never fetched again, so the address it ended on is
  // loaded when it was redirected, else the page on screen is reloaded, which is said in every
  // build with the status.
  async function show(url, cause, answered, post) {
    const { text, arrivedAt } = answered;
    const own = post !== null && !answered.redirected;
    const giveUp = (reason, detail) => {
      const [address, how] = landing(url, cause, post, answered);
      if (own) {
        fallBack(address, how, withStatus(reason, answered.status), {
          status: answered.status,
          ...detail,
        });
      } else fallBack(address, how, reason, detail);
    };
    // Hands the address over without a warning, unless the answer is a `POST`'s, which is always said.
    const giveUpQuietly = (reason, detail) => {
      if (own) return giveUp(reason, detail);
      const [address, how] = landing(url, cause, post, answered);
      handOver(address, how, reason, detail);
    };
    const answer = new DOMParser().parseFromString(text, "text/html");
    const apart = mixes(answer);
    if (apart) {
      giveUpQuietly(...apart);
      return OUTCOME.LOAD;
    }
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
      giveUp("the new page shares no slot with the page on screen", {});
      return OUTCOME.LOAD;
    }
    if (shared + 1 === onPage.length && shared + 1 === inAnswer.length) {
      // Every slot is the same: the same page, patched. Back and Forward put the scroll where
      // the entry left it; a link keeps it.
      remember(entryOnScreen, cause);
      const patched = patchPage(answer);
      arrivedAt.hash = url.hash;
      enter(arrivedAt, cause, replacing.has(url), own);
      onScreen = shown();
      entryOnScreen = entryKey();
      if (cause === CAUSE.HISTORY && positions.has(entryOnScreen)) put(positions.get(entryOnScreen));
      followHead(answer);
      await hydrate(patched.filter((element) => element.isConnected));
      return OUTCOME.PATCH;
    }
    const incoming = inAnswer[shared];
    if (!closingOf(onPage[shared]) || !closingOf(incoming)) {
      giveUp("the deepest shared slot has no closing comment", {
        slot: keyOf(onPage[shared]),
      });
      return OUTCOME.LOAD;
    }
    // The entry being left is the one whose content is on screen: Back and Forward have already
    // made another entry the current one, and so has a Back still on its way when a link is
    // followed. Its positions are read before the shell or the content changes.
    remember(entryOnScreen, cause);
    const patched = patchShell(answer, { page: onPage[shared], answer: incoming });
    // The patch keeps the slot's opening, unless it copied in an element around it; then the
    // slot is the copy's.
    const opening = onPage[shared].isConnected
      ? onPage[shared]
      : slots(document).find((node) => keyOf(node) === keyOf(incoming));
    const swapped = opening ? await swap(opening, incoming) : null;
    if (!swapped) {
      giveUp("the patched shell lost the shared slot", { slot: keyOf(incoming) });
      return OUTCOME.LOAD;
    }
    arrivedAt.hash = url.hash;
    enter(arrivedAt, cause, replacing.has(url), own);
    onScreen = shown();
    entryOnScreen = entryKey();
    place(cause, url.hash);
    followHead(answer);
    focusArrived(opening.parentElement ?? document.body, swapped);
    await hydrate([...patched, ...swapped].filter((element) => element.isConnected));
    return OUTCOME.SWAP;
  }

  // How long the pointer rests on a link before its page is fetched ahead, in milliseconds: a
  // pointer that only passes over it asks for nothing.
  const REST = 80;

  // How long a page fetched ahead is kept, in milliseconds, from the moment its answer was in;
  // and how many requests ahead are under way at once.
  const AHEAD_KEPT = 10000;
  const AHEAD_AT_ONCE = 3;

  // The pages fetched ahead, by the address without its fragment, oldest first: each is
  // `{ at, answer }`, `answer` a promise of what `requestRender` answers (`{ text, arrivedAt }`),
  // or of null when the answer was one to distrust. `at` is null while the request is under way,
  // and the moment its answer was in after. They live in this tab's memory only: nothing is
  // written to any storage, and nothing is shared with another tab.
  const ahead = new Map();

  // How many requests ahead are under way now.
  let aheadUnderWay = 0;

  // The address a page fetched ahead is kept under: the one the request is made for.
  const aheadKey = (url) => url.origin + url.pathname + url.search;

  // Whether the browser asks to save data, in which case nothing is fetched ahead.
  const savingData = () => navigator.connection?.saveData === true;

  // Drops the pages fetched ahead whose time is up. A request still under way is not dropped:
  // its address is not fetched again until its answer is in.
  function expireAhead() {
    const now = Date.now();
    for (const [key, held] of ahead) {
      if (held.at !== null && now - held.at >= AHEAD_KEPT) ahead.delete(key);
    }
  }

  // The page fetched ahead for `url`, taken out of those kept so it is used once: a promise of
  // `{ text, arrivedAt }` or null, or null when none is kept or its time is up.
  function heldAhead(url) {
    expireAhead();
    const key = aheadKey(url);
    const held = ahead.get(key);
    if (!held) return null;
    ahead.delete(key);
    return held.answer;
  }

  // Fetches the navigation render of `url` ahead and keeps it, when a navigation would take
  // it: not when one is kept or under way for its address, when the requests ahead under way
  // are all in use, or when the browser asks to save data. The answer is kept only when it is
  // one the navigator trusts; anything else (a failed request, an answer from another origin,
  // a 401, a server error, no navigation render, not HTML) is dropped, so a click on the link
  // asks as if nothing had been fetched. It leaves no trace on the page, in the state or in the
  // history, and is logged at debug level only, as a drop that is routine and not a fault. The
  // request is no navigation: a navigation under way is not touched.
  function fetchAhead(url) {
    if (savingData()) return;
    expireAhead();
    const key = aheadKey(url);
    if (ahead.has(key) || aheadUnderWay >= AHEAD_AT_ONCE) return;
    aheadUnderWay += 1;
    const held = { at: null, answer: null };
    held.answer = requestRender(url)
      .then((result) => {
        if (result.answer) return result.answer;
        const reason =
          result.failure ??
          (result.foreign ? "the answer came from another origin" : result.distrusted[0]);
        console.debug(`fundamental: a page fetched ahead is dropped: ${reason}.`, {
          url: url.href,
          ...(result.error ? { error: result.error } : {}),
        });
        return null;
      })
      .finally(() => {
        aheadUnderWay -= 1;
        held.at = Date.now();
      })
      .then((answer) => {
        if (answer === null && ahead.get(key) === held) ahead.delete(key);
        return answer;
      });
    ahead.set(key, held);
  }

  // Fetches ahead the page the link at `node` goes to, when the navigator would take a click on
  // it and it is no other fragment of the page on screen.
  function fetchAheadFrom(node) {
    const link = linkAt(node);
    const url = link && addressOf(link, false);
    if (url && !onThisPage(url)) fetchAhead(url);
  }

  // The link the pointer rests on, and the timer that fetches its page once it has rested.
  let resting = null;
  let restTimer = 0;

  // Forgets the link the pointer rested on, so a pointer that moves on asks for nothing.
  function leave() {
    clearTimeout(restTimer);
    resting = null;
  }

  // A pointer (a mouse or a pen) that comes onto a link and rests there for `REST` fetches the
  // page ahead; one that only passes over it, or leaves before, does not.
  document.addEventListener("pointerover", (event) => {
    if (event.pointerType === "touch") return;
    const link = linkAt(event.target);
    if (link === resting) return;
    leave();
    if (!link) return;
    resting = link;
    restTimer = setTimeout(() => {
      resting = null;
      fetchAheadFrom(link);
    }, REST);
  });
  document.addEventListener("pointerout", (event) => {
    if (resting && !resting.contains(event.relatedTarget)) leave();
  });

  // Drops every page fetched ahead, those still on their way too: an answer asked for before a
  // write is never shown after it, so a page opened next shows what was saved, and a person
  // who signed out never sees a page fetched while signed in. With nothing fetched it does
  // nothing and says nothing.
  function dropAhead() {
    ahead.clear();
  }

  // A mutation that went through drops the pages fetched ahead.
  document.addEventListener(WRITE, dropAhead);

  // A touch on a link and keyboard focus on it fetch ahead at once: neither rests.
  document.addEventListener("touchstart", (event) => fetchAheadFrom(event.target), {
    passive: true,
  });
  document.addEventListener("focusin", (event) => fetchAheadFrom(event.target));

  // A click on a link the navigator takes shows its page. A link to another fragment of the
  // page on screen is left to the browser, which scrolls and adds an entry; where the entry
  // being left was is remembered first, before the browser moves the page.
  document.addEventListener("click", (event) => {
    const url = taken(event);
    if (!url) return;
    if (onThisPage(url)) {
      remember(entryOnScreen, CAUSE.LINK);
      return;
    }
    // Until the islands are live the page is not one the navigator can keep: a click is the
    // browser's own page load, as it is when the islands failed to start.
    const hydration = root.getAttribute("data-hydration");
    if (hydration === "pending" || hydration === "failed") {
      if (DEVELOPMENT) {
        console.warn(
          `fundamental: hydration of the page is ${hydration}; the browser loads the link whole.`,
          { url: url.href },
        );
      }
      return;
    }
    event.preventDefault();
    navigate(url, CAUSE.LINK);
  });

  // A form the navigator takes shows the page at its address, as a link does, or, for a `POST`,
  // the page its action answers with. The form is never sent by the browser then, which is why
  // it is cancelled. A `POST` is sent once, here or by the browser: until the islands are live,
  // or when they failed to start, it is the browser's own.
  document.addEventListener("submit", (event) => {
    // Any form sent may write, whoever sends it (the navigator, an island's handler or the
    // browser): what was fetched ahead before it is not shown after it.
    dropAhead();
    const sending = sent(event);
    if (!sending) return;
    // A `POST` is sent once: while one is on its way a second press sends nothing, so the
    // server never sees the form twice.
    if (sending.post && active?.post) {
      event.preventDefault();
      return;
    }
    if (sending.post) {
      const hydration = root.getAttribute("data-hydration");
      if (hydration === "pending" || hydration === "failed") return;
    }
    event.preventDefault();
    navigate(sending.url, CAUSE.FORM, sending.post);
  });

  // An island's call to navigate: the same address checks as a link's (http or https, this
  // origin), and the same navigation. The event is cancelled when it is taken, which tells the
  // caller the navigator is running; an address it does not take is the caller's to load whole.
  // A fragment of the page on screen is the browser's to scroll to.
  document.addEventListener(REQUEST, (event) => {
    const asked = event.detail;
    if (!asked || typeof asked.href !== "string") return;
    let url;
    try {
      url = new URL(asked.href, document.baseURI);
    } catch (error) {
      console.warn("fundamental: an address to navigate to could not be read.", { error });
      return;
    }
    if (url.protocol !== "http:" && url.protocol !== "https:") return;
    if (url.origin !== location.origin) return;
    event.preventDefault();
    if (asked.replace === true) replacing.add(url);
    if (onThisPage(url)) {
      remember(entryOnScreen, CAUSE.CODE);
      if (replacing.has(url)) location.replace(url);
      else location.assign(url);
      return;
    }
    navigate(url, CAUSE.CODE);
  });

  // Back and Forward to an entry whose content is not on screen show its page by its address:
  // an entry a page's script pushed is handled like any other. Back to the content on screen
  // while another page is on its way cancels that one. Between entries of the page on screen
  // (another fragment), the page is put back where the person left the entry. An entry the
  // browser has just added for a fragment of this page holds no state yet: it is given its key,
  // and the browser's scrolling to the fragment stands.
  window.addEventListener("popstate", () => {
    const added = history.state === null;
    keyEntry();
    if (shown() !== onScreen) {
      navigate(new URL(location.href), CAUSE.HISTORY);
      return;
    }
    if (current) {
      const returned = current;
      returned.abort(RETURNED);
      current = null;
      finish(returned, OUTCOME.SUPERSEDED);
    }
    if (added) {
      entryOnScreen = entryKey();
      console.debug(
        "fundamental: the browser added this entry for a fragment of the page on screen; it is given a key, and the browser's scrolling stands.",
        { url: location.href, entry: entryOnScreen, hash: location.hash },
      );
      return;
    }
    remember(entryOnScreen, CAUSE.HISTORY);
    entryOnScreen = entryKey();
    restore();
  });

  // The entry on screen is left without a navigation when the page is hidden; what is
  // remembered then is what a full page load of the entry finds.
  window.addEventListener("pagehide", () => remember(entryOnScreen, HIDDEN));
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") remember(entryOnScreen, HIDDEN);
  });

  history.scrollRestoration = "manual";
  entryOnScreen = keyEntry();
  storage = openStorage();
  load();
  placeLoaded();
})();
