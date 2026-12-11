/// A navigation render's answer: the document and whether it carried the navigation render's
/// response header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Navigated {
    /// The document, sent whole.
    pub document: String,
    /// Whether the answer carried the navigation render's response header.
    pub has_navigation_render_header: bool,
}
