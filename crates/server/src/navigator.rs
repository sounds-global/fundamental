/// Where every app serves the navigator script, linked by version.
pub const NAVIGATOR_PATH: &str = "/_fundamental/navigator.js";

/// The navigator script, a fixed text compiled into the framework.
pub(crate) const NAVIGATOR_SCRIPT: &str = include_str!("navigator.js");
