//! Running a statement on a fixture page, for its effect.

use fundamental_test_browser::Page;

/// Runs `script`, a statement, for its effect on the page.
///
/// # Panics
/// When the script throws.
pub async fn run(page: &Page, script: &str) {
    let _: bool = page
        .eval(&format!("(() => {{ {script}; return true; }})()"))
        .await
        .expect("the script runs");
}
