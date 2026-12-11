//! [`LET_GO`], the address that lets the held answers of `/slow` go, and [`let_go`], which asks
//! it.

use crate::Fixture;

/// The address a test asks, with a plain `GET`, to let the answers of `/slow` go: the fixture
/// sends every answer it held and holds none after.
pub const LET_GO: &str = "/slow/go";

/// Lets the held answers of `/slow` go: asks [`LET_GO`] of `fixture`.
///
/// # Panics
///
/// When the request fails or is not answered with a success.
pub async fn let_go(fixture: &Fixture) {
    reqwest::get(fixture.url(LET_GO))
        .await
        .and_then(reqwest::Response::error_for_status)
        .expect("the held answers are let go");
}
