//! Checking that a fixture page was shown at one place from its first frame.

use fundamental_test_browser::Page;

use crate::frames_showing;

/// Asserts that every frame that showed `heading` showed it at `offset`.
///
/// # Panics
/// When a frame showed it elsewhere.
pub async fn every_frame_at(page: &Page, heading: &str, offset: i64) {
    let offsets = frames_showing(page, heading).await;
    assert!(
        offsets.iter().all(|top| *top == offset),
        "{heading} is shown at {offset} from its first frame: {offsets:?}"
    );
}
