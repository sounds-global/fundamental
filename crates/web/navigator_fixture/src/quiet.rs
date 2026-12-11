//! Waiting for something that must not happen.

use fundamental_test_browser::Page;

use crate::pause::pause;

/// Waits long enough for a request, were one to be made, to have been.
///
/// A test that asserts nothing happened has no state to wait for, so this wait is bounded by
/// time alone: 700 ms, well beyond what the navigator takes to ask after the event that would
/// make it ask.
///
/// # Panics
/// When the page does not answer.
pub async fn quiet(page: &Page) {
    pause(page, 700).await;
}
