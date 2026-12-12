use fundamental_core::escape;
use tracing::warn;

use crate::in_language::in_language;
use crate::navigation_render::BUILD_META;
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
    /// The end of the shell's `<head>`, whatever the shell is, gets the build's name (a `<meta>`
    /// named [`BUILD_META`](crate::BUILD_META)), so a document of the app's own carries it
    /// without being changed.
    #[must_use]
    pub fn into_document(self, shell: impl FnOnce(&PageContext, &str) -> String) -> String {
        let document = in_language(self.context.locale(), || shell(&self.context, &self.body));
        name_the_build(&self.context, document)
    }

    /// Consumes this and returns the body alone.
    #[must_use]
    pub fn into_body(self) -> String {
        self.body
    }
}

/// `document` with the build's name at the end of its head.
///
/// The head's closing tag is found whatever its case. A document with no head is left as it is,
/// and the miss is logged.
fn name_the_build(context: &PageContext, mut document: String) -> String {
    // ASCII lowercasing keeps every byte offset, so the match indexes `document` itself.
    let Some(at) = document.to_ascii_lowercase().find("</head>") else {
        warn!(
            request_id = context.request_id(),
            locale = ?context.locale(),
            "the build was not named: the document has no head"
        );
        return document;
    };
    document.insert_str(at, &build_markup(context.build_name().as_str()));
    document
}

/// The head markup that names the build, escaped for its attribute.
fn build_markup(build_name: &str) -> String {
    format!(
        "<meta name=\"{BUILD_META}\" content=\"{}\">",
        escape(build_name)
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use fundamental_core::asset::{AssetAddresses, AssetVersion};
    use fundamental_server::BuildName;

    use super::*;

    #[test]
    fn a_document_names_the_build_without_being_changed() {
        let page = RenderedPage::new(PageContext::new(Vec::new(), "req"), String::new());
        let html = page.into_document(|_, _| {
            "<html><head><title>x</title></head><body></body></html>".to_owned()
        });
        assert_eq!(
            html,
            "<html><head><title>x</title><meta name=\"fundamental-build\" content=\"unversioned\"></head><body></body></html>"
        );
    }

    #[test]
    fn a_document_of_the_apps_own_names_the_build_once() {
        let version =
            AssetVersion::parse("q83vEjRWeJCrze8SNFZ4kKvN7xI0VniQq83vEjRWeJA").expect("valid");
        let mut addresses = AssetAddresses::default();
        addresses.insert("/_f/app.css", version);
        let name = BuildName::of(&addresses);
        let context = PageContext::new(Vec::new(), "req").with_asset_addresses(Arc::new(addresses));
        let html = RenderedPage::new(context, "<p>hi</p>".to_owned()).into_document(|_, body| {
            format!(
                "<!doctype html><html><head><title>Own</title></head><body>{body}</body></html>"
            )
        });
        let meta = format!("<meta name=\"fundamental-build\" content=\"{name}\">");
        assert_eq!(html.matches(&meta).count(), 1, "{html}");
        assert_eq!(html.matches("fundamental-build").count(), 1, "{html}");
        let (head, _) = html.split_once("</head>").expect("a head");
        assert!(head.contains(&meta), "{html}");
        assert!(
            head.starts_with("<!doctype html><html><head><title>Own</title>"),
            "{html}"
        );
    }

    #[test]
    fn a_build_name_cannot_break_out_of_its_attribute() {
        let markup = build_markup("\"><script>alert(1)</script>");
        assert!(!markup.contains("<script"), "{markup}");
        assert!(
            markup.contains("content=\"&quot;&gt;&lt;script&gt;"),
            "{markup}"
        );
    }

    #[test]
    fn a_head_closed_in_capitals_still_names_the_build() {
        let page = RenderedPage::new(PageContext::new(Vec::new(), "req"), String::new());
        let html = page.into_document(|_, _| "<HTML><HEAD></HEAD><BODY></BODY></HTML>".to_owned());
        assert_eq!(
            html,
            "<HTML><HEAD><meta name=\"fundamental-build\" content=\"unversioned\"></HEAD><BODY></BODY></HTML>"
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
