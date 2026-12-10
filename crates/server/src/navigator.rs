/// The request header that asks for a navigation render of a page.
///
/// Only its presence counts: any value, an empty one included, asks the same. A navigation
/// render is the document a page load gets, fully resolved, with nothing in it that must run in
/// the browser to put it together and no serialised resource data. The header changes how a page
/// is sent, never who may see it: every page response varies on it, and a navigation render is
/// never stored by a shared cache.
pub const NAVIGATE_HEADER: &str = "Fundamental-Navigate";

/// Where every app serves the navigator script, linked by version.
pub const NAVIGATOR_PATH: &str = "/_fundamental/navigator.js";

/// The navigator script, a fixed text compiled into the framework.
pub(crate) const NAVIGATOR_SCRIPT: &str = include_str!("navigator.js");
