//! [`LET_GO`], the address that lets the held answers of `/slow` go.

/// The address a test asks, with a plain `GET`, to let the answers of `/slow` go: the fixture
/// sends every answer it held and holds none after.
pub const LET_GO: &str = "/slow/go";
