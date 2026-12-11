// The navigator: a click on a link to another page of this app changes only the content.
//
// It fetches the page's navigation render, compares the slot keys of the page on screen with
// the answer's, outermost first, and swaps what lies below the deepest slot both share. The
// shell, everything outside that slot, keeps its nodes. The head follows the new page: its
// title, and its page values (description, canonical, alternates, social tags, structured
// data) by key; every other node of the head stays. Back and Forward to an entry whose
// content is not on screen show its page the same way, without adding an entry. Every click it
// does not take is the browser's, and every answer it does not trust ends in a full page load
// of the address: a request that fails, a 401, a server error, an answer that is no navigation
// render or not HTML, and one that ended on another origin. An answer the server sent and the
// navigator does not trust says why in one console line in development and in none outside it;
// a request or a read that fails, an answer that ended on another origin, and an answer that
// fits no slot of the page on screen, says why in one warning in every build. A not-found page,
// and any other client error that is a navigation render, is swapped in under the root layout,
// inside the shell.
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
  function distrust(response) {
    const status = response.status;
    if (status === 401) return ["the answer is a 401: the page asks for a signed-in reader", { status }];
    if (status >= 500) return ["the answer is a server error", { status }];
    if (!response.headers.has(RENDER)) return [`the answer carries no ${RENDER} header`, { status }];
    const type = (response.headers.get("content-type") ?? "").split(";")[0].trim().toLowerCase();
    if (type !== HTML) return ["the answer is not HTML", { contentType: type }];
    return null;
  }

  // Whether `navigation` was dropped for a newer one or by Back and Forward, which is logged.
  function dropped(navigation, url) {
    if (!navigation.signal.aborted) return false;
    console.info(`fundamental: ${navigation.signal.reason}; this navigation is dropped.`, {
      url: url.href,
    });
    return true;
  }

  // Swaps what lies between `opening` and its closing comment for what lies between `incoming`
  // and its closing comment in the answer, and answers the elements put in.
  function swap(opening, incoming) {
    const closing = closingOf(opening);
    const incomingClosing = closingOf(incoming);
    if (!closing || !incomingClosing) return null;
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
  // does. A page without a bundle has none to bring to life.
  async function hydrate(arrived) {
    if (typeof window.__hydrateWithin !== "function") return;
    for (const element of arrived) {
      try {
        await window.__hydrateWithin(element);
      } catch (error) {
        console.error("fundamental: an island that arrived by navigation did not start.", error);
      }
    }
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

  // Brings the head in line with `answer`'s: the title is replaced, and each page value is
  // matched by its key. A value in both is the same node with the answer's value; a value only
  // the page on screen has is removed; one only the answer has is put in, beside the others.
  // Every other node of the head stays as it is.
  function followHead(answer) {
    document.title = answer.title;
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
    // Only this origin is asked: a redirect to another one fails the request rather than send it
    // there, and the address clicked is then loaded whole, where the browser follows it.
    let response;
    try {
      response = await fetch(url, {
        headers: { [NAVIGATE]: "1", Accept: HTML },
        credentials: "same-origin",
        mode: "same-origin",
        signal: navigation.signal,
      });
    } catch (error) {
      if (dropped(navigation, url)) return;
      if (current === navigation) current = null;
      fallBack(
        url,
        cause,
        "the navigation render could not be fetched: the request failed, or was redirected to another origin",
        { error },
      );
      return;
    }
    if (current !== navigation) return;
    const arrivedAt = new URL(response.url || url);
    // The request's same-origin mode already fails a redirect to another origin before any
    // answer exists. This check stays as a second guard, so no change to how the request is
    // made can ever let a foreign answer be read into the shell. It is checked before anything
    // of the answer is read, and it is no answer the server meant to send: it warns in every
    // build.
    if (arrivedAt.origin !== location.origin) {
      current = null;
      fallBack(url, cause, "the answer came from another origin", { answeredFrom: arrivedAt.origin });
      return;
    }
    const distrusted = distrust(response);
    if (distrusted) {
      current = null;
      handOver(url, cause, ...distrusted);
      return;
    }
    let text;
    try {
      text = await response.text();
    } catch (error) {
      if (dropped(navigation, url)) return;
      if (current === navigation) current = null;
      fallBack(url, cause, "the navigation render could not be read", { error });
      return;
    }
    if (current !== navigation) return;
    current = null;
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
    const arrived = swap(onPage[shared], inAnswer[shared]);
    if (!arrived) {
      fallBack(url, cause, "the deepest shared slot has no closing comment", {
        slot: keyOf(onPage[shared]),
      });
      return;
    }
    arrivedAt.hash = url.hash;
    enter(arrivedAt, cause);
    onScreen = shown();
    followHead(answer);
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
