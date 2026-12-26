/// What a [`StaticExport`](crate::StaticExport) wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct StaticExportReport {
    /// Every address written as `<address>/index.html`, sorted.
    pub pages: Vec<String>,
    /// How many files were written beside the pages: stylesheets, scripts, images and documents.
    pub files: usize,
}
