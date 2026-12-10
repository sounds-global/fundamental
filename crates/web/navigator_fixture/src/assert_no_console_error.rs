//! Checking that a page's console stayed clean.

use fundamental_test_browser::Page;

/// Asserts `page` wrote no error to its console and threw nothing.
///
/// # Panics
/// When it did, with what its console holds.
pub fn assert_no_console_error(page: &Page) {
    let console = page.console();
    assert!(
        console
            .iter()
            .all(|line| line.level != "error" && line.level != "exception"),
        "{console:?}"
    );
}
