//! [`SurfaceAddition`]: one surface being added to one app.

use crate::Surface;
use crate::helpers::AppDomains;

/// A surface `fun add surface` adds to an app, with what the app's files need to know of it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SurfaceAddition<'a> {
    /// The app's name, as `fun.toml` and `apps/<app>` spell it.
    pub(crate) app: &'a str,
    /// The surface being added.
    pub(crate) kind: Surface,
    /// Whether the app already serves a web surface, which gates server code to its `ssr` build.
    pub(crate) web: bool,
    /// The domain crates the app depends on, which comments and features name.
    pub(crate) domains: &'a AppDomains,
}
