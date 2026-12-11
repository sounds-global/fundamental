//! The loader of `/slow`: it answers only once a test has let the page's answers go.

use fundamental::web::{LoadCx, PageRefusal};

use crate::PageState;
use crate::held::until_let_go;

/// Waits until a test lets `/slow`'s answers go, then gives the page its sentence.
///
/// # Errors
/// None: the page is always shown once it is let go.
pub async fn load(_cx: LoadCx<PageState>) -> Result<String, PageRefusal> {
    until_let_go().await;
    Ok("It arrived once it was let go.".to_owned())
}
