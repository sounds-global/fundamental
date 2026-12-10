/// The response header that names an answer as a navigation render, with the value
/// [`NAVIGATION_RENDER`]. A page load never carries it.
pub const NAVIGATION_RENDER_HEADER: &str = "Fundamental-Navigation";

/// The value of [`NAVIGATION_RENDER_HEADER`] on a navigation render.
pub const NAVIGATION_RENDER: &str = "render";

/// The response header that names the build of the app a navigation render came from.
///
/// Its value is the same build name the document carries in its head, under [`BUILD_META`].
pub const BUILD_HEADER: &str = "Fundamental-Build";

/// The `name` of the `<meta>` in every document's head whose `content` names the app's build.
pub const BUILD_META: &str = "fundamental-build";
