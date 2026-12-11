//! Letting time pass in a fixture page.

use fundamental_test_browser::Page;

/// Lets `milliseconds` pass in the page.
///
/// # Panics
/// When the page does not answer.
pub async fn pause(page: &Page, milliseconds: u32) {
    let _: bool = page
        .eval(&format!(
            "new Promise((done) => setTimeout(() => done(true), {milliseconds}))"
        ))
        .await
        .expect("the page waits");
}
