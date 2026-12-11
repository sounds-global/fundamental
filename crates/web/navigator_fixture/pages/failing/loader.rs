//! What `/failing` waits for: a load that always fails on the server.

use fundamental::AnyError;
use fundamental::web::{LoadCx, PageRefusal, ServerError};

use crate::PageState;

/// Fails as a load from a store that is down does, so the page is answered with a server error.
///
/// # Errors
/// Always: [`PageRefusal::Failed`] with an internal error.
pub async fn load(_cx: LoadCx<PageState>) -> Result<String, PageRefusal> {
    Err(PageRefusal::Failed(AnyError::new(ServerError::internal(
        "the fixture's store is down",
    ))))
}
