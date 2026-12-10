use fundamental_core::escape;
use fundamental_server::NAVIGATOR_PATH;
use tracing::warn;

use crate::in_language::in_language;
use crate::page_context::PageContext;

/// What [`render_page`](crate::render_page) produces: the page body and the [`PageContext`] it saw.
#[derive(Debug, Clone)]
pub struct RenderedPage {
    context: PageContext,
    body: String,
}

impl RenderedPage {
    /// Pairs a rendered `body` with the `context` that produced it.
    #[must_use]
    pub fn new(context: PageContext, body: String) -> Self {
        Self { context, body }
    }

    /// The context the page rendered with — its reader, its language, its params.
    #[must_use]
    pub fn context(&self) -> &PageContext {
        &self.context
    }

    /// The rendered page body, to be wrapped in a document shell.
    #[must_use]
    pub fn body(&self) -> &str {
        &self.body
    }

    /// Wraps the body in `shell`, inside the language the page rendered in.
    ///
    /// The navigator script is loaded from the end of the shell's `<head>`, whatever the shell is.
    #[must_use]
    pub fn into_document(self, shell: impl FnOnce(&PageContext, &str) -> String) -> String {
        let document = in_language(self.context.locale(), || shell(&self.context, &self.body));
        load_navigator(&self.context, document)
    }

    /// Consumes this and returns the body alone.
    #[must_use]
    pub fn into_body(self) -> String {
        self.body
    }
}

/// `document` with the navigator script loaded as a module at the end of its head.
///
/// The head's closing tag is found whatever its case. A document with no head has nowhere to load
/// a script from: it is left as it is, and the miss is logged.
fn load_navigator(context: &PageContext, mut document: String) -> String {
    // ASCII lowercasing keeps every byte offset, so the match indexes `document` itself.
    let Some(at) = document.to_ascii_lowercase().find("</head>") else {
        warn!(
            request_id = context.request_id(),
            locale = ?context.locale(),
            "the navigator script was not loaded: the document has no head"
        );
        return document;
    };
    let url = escape(&context.asset_url(NAVIGATOR_PATH).to_string());
    document.insert_str(
        at,
        &format!("<script type=\"module\" src=\"{url}\"></script>"),
    );
    document
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_loads_the_navigator_without_being_changed() {
        let page = RenderedPage::new(PageContext::new(Vec::new(), "req"), String::new());
        let html = page.into_document(|_, _| {
            "<html><head><title>x</title></head><body></body></html>".to_owned()
        });
        assert_eq!(
            html,
            "<html><head><title>x</title><script type=\"module\" src=\"/_fundamental/navigator.js\"></script></head><body></body></html>"
        );
    }

    #[test]
    fn a_head_closed_in_capitals_still_loads_the_navigator() {
        let page = RenderedPage::new(PageContext::new(Vec::new(), "req"), String::new());
        let html = page.into_document(|_, _| "<HTML><HEAD></HEAD><BODY></BODY></HTML>".to_owned());
        assert_eq!(
            html,
            "<HTML><HEAD><script type=\"module\" src=\"/_fundamental/navigator.js\"></script></HEAD><BODY></BODY></HTML>"
        );
    }

    #[test]
    fn a_document_with_no_head_is_left_as_it_is() {
        let page = RenderedPage::new(PageContext::new(Vec::new(), "req"), String::new());
        let html = page.into_document(|_, _| "<p>bare</p>".to_owned());
        assert_eq!(html, "<p>bare</p>");
    }

    #[test]
    fn a_rendered_page_carries_both_halves() {
        let context = PageContext::new(Vec::new(), "req-1");
        let rendered = RenderedPage::new(context, "<p>hi</p>".to_owned());
        assert_eq!(rendered.context().request_id(), "req-1");
        assert_eq!(rendered.body(), "<p>hi</p>");
        assert_eq!(rendered.into_body(), "<p>hi</p>");
    }
}
