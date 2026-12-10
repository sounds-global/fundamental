/// The request header that asks for a navigation render of a page.
///
/// Only its presence counts: any value, an empty one included, asks the same. A navigation
/// render is the document a page load gets, fully resolved, with nothing in it that must run in
/// the browser to put it together and no serialised resource data. The header changes how a page
/// is sent, never who may see it.
pub const NAVIGATE_HEADER: &str = "Fundamental-Navigate";

/// The response header that names an answer as a navigation render, with the value
/// [`NAVIGATION_RENDER`]. A page load never carries it.
pub const NAVIGATION_RENDER_HEADER: &str = "Fundamental-Navigation";

/// The value of [`NAVIGATION_RENDER_HEADER`] on a navigation render.
pub const NAVIGATION_RENDER: &str = "render";
