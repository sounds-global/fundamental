//! Asking a fixture page for reduced motion.

use serde_json::json;

use fundamental_test_browser::Page;

/// Tells the page the person asked for reduced motion, as their system setting does.
///
/// # Panics
/// When the browser refuses.
pub async fn reduce_motion(page: &Page) {
    page.call(
        "Emulation.setEmulatedMedia",
        json!({ "features": [{ "name": "prefers-reduced-motion", "value": "reduce" }] }),
    )
    .await
    .expect("the browser emulates reduced motion");
}
