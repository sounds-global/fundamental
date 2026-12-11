//! What a test reads on a fixture page beyond what it shows: what the stand-in bundle recorded.

use fundamental_test_browser::Page;

/// The names of the islands the stand-in bundle brought to life, and of those it disposed, each
/// in order.
///
/// # Panics
/// When the page carries no stand-in's record: it was served the real bundle.
pub async fn stand_in_record(page: &Page) -> (Vec<String>, Vec<String>) {
    page.eval("[window.__standIn.hydrated, window.__standIn.disposed]")
        .await
        .expect("reads the stand-in's record")
}
