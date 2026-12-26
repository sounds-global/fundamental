use tracing::warn;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, Element, HtmlElement};

use super::navigation_error::told;

/// The `id` of the element page changes are announced in.
const ANNOUNCER: &str = "fundamental-announcer";

/// How the element is kept off the screen and in the accessibility tree.
const OFF_SCREEN: [(&str, &str); 8] = [
    ("position", "absolute"),
    ("width", "1px"),
    ("height", "1px"),
    ("margin", "-1px"),
    ("padding", "0"),
    ("overflow", "hidden"),
    ("clip-path", "inset(50%)"),
    ("white-space", "nowrap"),
];

/// Says each page change to a screen reader, which hears nothing of a swap by itself.
///
/// It keeps one polite live region at the end of the body, off screen, and writes the new
/// page's title into it: a reader hears the title once what it is saying is over, as it hears
/// one after a page load.
pub(crate) struct Announcer {
    document: Document,
}

impl Announcer {
    /// An announcer for `document`, whose live region is put in now, so a reader knows it
    /// before its first change.
    pub(crate) fn new(document: Document) -> Self {
        let announcer = Self { document };
        announcer.region();
        announcer
    }

    /// Announces that the page named `title` is on screen.
    pub(crate) fn announce(&self, title: &str) {
        if let Some(region) = self.region() {
            region.set_text_content(Some(title));
        }
    }

    /// The live region, made again when a swap of the whole body took it away.
    fn region(&self) -> Option<Element> {
        if let Some(region) = self.document.get_element_by_id(ANNOUNCER) {
            return Some(region);
        }
        let made = self.document.create_element("div").and_then(|region| {
            region.set_id(ANNOUNCER);
            region.set_attribute("role", "status")?;
            region.set_attribute("aria-live", "polite")?;
            region.set_attribute("aria-atomic", "true")?;
            keep_off_screen(&region)?;
            let body = self.document.body().ok_or("the document has no body")?;
            body.append_child(&region)?;
            Ok(region)
        });
        made.inspect_err(
            |error| warn!(error = %told(error), "page changes cannot be announced to a screen reader"),
        )
        .ok()
    }
}

/// Keeps `region` off the screen, through its style object, which a policy against inline
/// styles lets by.
fn keep_off_screen(region: &Element) -> Result<(), JsValue> {
    let Some(styled) = region.dyn_ref::<HtmlElement>() else {
        return Ok(());
    };
    let style = styled.style();
    OFF_SCREEN
        .into_iter()
        .try_for_each(|(property, value)| style.set_property(property, value))
}
