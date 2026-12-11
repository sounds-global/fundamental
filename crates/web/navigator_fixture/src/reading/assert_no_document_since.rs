//! [`assert_no_document_since`], checking a page was not loaded whole after a point a test took.

use fundamental_test_browser::{Page, ResourceType};
use tracing::instrument;

use crate::reading::requests_since;

/// Asserts that none of the requests the page made after its first `before` loaded a document:
/// whatever the test did since was done without a full page load.
///
/// # Panics
/// When one of them loaded a document, naming every request since `before`.
#[instrument(skip(page))]
pub fn assert_no_document_since(page: &Page, before: usize) {
    let requests = requests_since(page, before);
    assert!(
        !requests
            .iter()
            .any(|request| request.resource == ResourceType::Document),
        "{requests:?}"
    );
}
