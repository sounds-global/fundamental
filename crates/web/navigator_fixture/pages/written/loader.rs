//! The loader of `/written`: how many writes the controls' "Save" made.

use fundamental::web::{LoadCx, PageRefusal};

use crate::PageState;

/// The sentence the page shows: `Writes: <count>`.
///
/// # Errors
/// None: the page is always shown.
pub async fn load(cx: LoadCx<PageState>) -> Result<String, PageRefusal> {
    Ok(format!("Writes: {}", cx.state().written()))
}
