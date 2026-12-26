use fundamental_core::Error as _;
use tracing::{info, warn};
use web_sys::window;

use super::navigator::Navigator;

/// The attribute of the root element a navigator declares itself on.
const NAVIGATION: &str = "data-navigation";

/// Turns on navigation in place for the app: a followed link swaps the part of the page that
/// differs instead of loading a document, and the browser's history, title and head follow.
///
/// An app opts in by calling it once in its hydration set-up, the bundle's `hydrate` export:
/// `hydrate_with(navigate_in_place)`, or inside the closure an app already gives
/// [`hydrate_with`](crate::hydrate_with). An app that does not is navigated by the browser, as
/// before. Every document of an app that opts in has to load the bundle, which a document
/// shell that names one does on every page.
///
/// # What is navigated in place
///
/// A click on a link of the page's own origin, with the main button and no modifier key, that
/// opens in its own window. A link is left to the browser when it leaves the origin, has a
/// `target` other than `_self`, has `download` or `rel="external"`, only names a place in the
/// page on screen, or sits in an element with `data-navigation="reload"`. A form is always the
/// browser's.
///
/// # What a navigation does
///
/// It fetches the address as a navigation render (a static host answers the exported
/// document, which is one) and compares the slots of the answer with those on screen. The
/// outermost slot whose key differs is replaced, so each layout the two pages share stays as
/// it is, with its islands and their state; the islands of what leaves are disposed, and
/// those of what arrives brought to life. The title, the head's descriptive elements and the
/// root element's language follow the new page, and the address becomes a new history entry;
/// going back or forward swaps the same way.
///
/// The reader is then put where a page load would have put them. The window is scrolled to
/// the top of a new page, or to the place its address names (`#install`); going back or
/// forward scrolls to where the entry was left, and so does a reload, since the navigator
/// takes scroll restoration over from the browser (`history.scrollRestoration` is `manual`).
/// Focus moves to that place, else to the first `<h1>` of what was put in, else to the main
/// region, without scrolling; an element that could not take focus is given `tabindex="-1"`.
/// The page's title is written into a polite live region at the end of the body
/// (`#fundamental-announcer`, kept off screen), so a screen reader says it.
///
/// # What makes it feel immediate
///
/// The page of a link is fetched ahead of its click, once the reader shows they are about to
/// follow it: the pointer rests on it for a moment, a finger touches it, or the keyboard's
/// focus reaches it. The click then puts that fetch on screen. One page is held at a time,
/// for half a minute, and nothing is fetched ahead for a reader whose browser says to save
/// data. A page must therefore be safe to `GET` without being asked for, as any page is.
///
/// A navigation that takes longer than a moment shows a thin line along the top of the
/// window (`#fundamental-progress`) until its page is on screen; a faster one shows nothing.
/// The line takes the text colour, or `--fundamental-progress` when the app's stylesheet sets
/// it.
///
/// Where the browser has view transitions the swap is made inside one
/// (`document.startViewTransition`), so the old page cross-fades into the new and the app's
/// stylesheet can say otherwise with `::view-transition-*` and `view-transition-name`. A
/// reader who asked for less motion (`prefers-reduced-motion: reduce`) gets the swap at once
/// and a line that does not grow.
///
/// The root element says `data-navigation="busy"` while a navigation is under way and
/// `"idle"` otherwise, and the document hears `fundamental:navigation` at each change.
///
/// # When the page is loaded instead
///
/// Whenever the navigation cannot be made in place, and the reason is logged: the fetch
/// fails, the answer is not an HTML page of this origin, its status is neither a success nor
/// `404` (a not-found page is put on screen), it comes from another build of the app (its
/// `fundamental-build` differs), or the swap or the islands fail.
///
/// # Limits
///
/// A click an island cancels after the navigator has seen it is still navigated: give such a
/// link no `href`, or mark it `data-navigation="reload"`. A `<script>` in the part put on
/// screen does not run; a page's own module script in the head does, once.
#[expect(
    clippy::cognitive_complexity,
    reason = "each tracing event's expansion is counted"
)]
pub fn navigate_in_place() {
    let Some(window) = window() else {
        warn!("navigation in place needs a window; the browser navigates");
        return;
    };
    let Some(document) = window.document() else {
        warn!("navigation in place needs a document; the browser navigates");
        return;
    };
    let declared = document
        .document_element()
        .is_some_and(|root| root.has_attribute(NAVIGATION));
    if declared {
        warn!("`navigate_in_place` ran again on a page that navigates in place; once is kept");
        return;
    }
    match Navigator::start(window, document) {
        Ok(_) => info!("the page navigates in place"),
        Err(error) => {
            warn!(code = error.error_code(), %error, "navigation in place did not start; the browser navigates");
        }
    }
}
