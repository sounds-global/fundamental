//! The loader of `/slow`: it answers only once a test has let the page's answers go.

use fundamental::web::{LoadCx, PageRefusal};

use crate::PageState;

/// Waits until a test lets `/slow`'s answers go, through the fixture's hold, then gives the page
/// its sentence.
///
/// # Errors
/// None: the page is always shown once it is let go.
pub async fn load(cx: LoadCx<PageState>) -> Result<String, PageRefusal> {
    cx.state().until_let_go().await;
    Ok("It arrived once it was let go.".to_owned())
}
