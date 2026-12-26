/// What a [`StaticExport`](crate::StaticExport) wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct StaticExportReport {
    /// Every address written as `<address>/index.html`, sorted.
    pub pages: Vec<String>,
    /// How many files were written beside the pages: stylesheets, scripts, images and documents.
    pub files: usize,
    /// The template of every page left out with [`Route::static_export`](crate::Route::static_export), sorted.
    pub left_out: Vec<String>,
    /// Whether the router's not-found page was written as `404.html`.
    pub not_found: bool,
}
