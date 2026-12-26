use tracing::{debug, warn};
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, FocusOptions, HtmlElement};

use super::navigation_error::told;

/// Moves focus to where a reader of the new page starts: the `place` its address names, else
/// the first main heading of what was put in, else the page's main region, else its body.
///
/// A page load puts focus at the top of the document; a swap leaves it on the link that was
/// followed, or nowhere when that link left the page. The element is made focusable by script
/// only (`tabindex="-1"`) when it is not focusable already, and focusing it does not scroll.
#[expect(
    clippy::cognitive_complexity,
    reason = "each tracing event's expansion is counted"
)]
pub(crate) fn focus_page(document: &Document, put_in: &[Element], place: Option<Element>) {
    let target = place
        .or_else(|| put_in.iter().find_map(heading_of))
        .or_else(|| document.query_selector("main, [role=\"main\"]").ok()?)
        .or_else(|| document.body().map(Into::into));
    let Some(target) = target.and_then(|target| target.dyn_into::<HtmlElement>().ok()) else {
        debug!("the new page has nothing to move focus to");
        return;
    };
    if !target.has_attribute("tabindex")
        && let Err(error) = target.set_attribute("tabindex", "-1")
    {
        warn!(error = %told(&error), "the new page's start could not be made focusable");
    }
    let quietly = FocusOptions::new();
    quietly.set_prevent_scroll(true);
    if let Err(error) = target.focus_with_options(&quietly) {
        warn!(error = %told(&error), "focus was not moved to the new page");
    }
}

/// The first main heading in `element`, itself included.
fn heading_of(element: &Element) -> Option<Element> {
    if element.tag_name().eq_ignore_ascii_case("h1") {
        return Some(element.clone());
    }
    element.query_selector("h1").ok()?
}
