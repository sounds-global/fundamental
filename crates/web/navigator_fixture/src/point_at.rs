//! Resting the pointer on a link of a fixture page.

use fundamental_test_browser::Page;

use crate::reading::literal;
use crate::run::run;

/// The pointer comes onto the link `selector`, as a mouse does.
///
/// # Panics
/// When the script throws, for instance when nothing matches `selector`.
pub async fn point_at(page: &Page, selector: &str) {
    run(
        page,
        &format!(
            "document.querySelector({}).dispatchEvent(new PointerEvent('pointerover', \
             {{ bubbles: true, pointerType: 'mouse' }}))",
            literal(selector)
        ),
    )
    .await;
}
