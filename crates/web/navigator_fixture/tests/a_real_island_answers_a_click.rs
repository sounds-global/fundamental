//! A fixture page served with the real island bundle: its counter island, hydrated from wasm,
//! counts a click.

use std::time::Duration;

use fundamental_navigator_fixture::{
    Fixture, Islands, assert_no_console_error, in_the_browser_with, open,
};
use fundamental_test_browser::Page;

/// The page's own counter, in the content beside the shell.
const PAGE_COUNTER: &str = "main button";

#[tokio::test(flavor = "multi_thread")]
async fn a_real_counter_island_counts_a_click_without_a_console_error() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let before: String = page
            .eval(&format!(
                "document.querySelector('{PAGE_COUNTER}').textContent"
            ))
            .await
            .expect("reads the counter");
        assert_eq!(before, "Page clicks: 0");

        page.click(PAGE_COUNTER).await.expect("clicks the counter");
        page.wait_for(
            &format!("document.querySelector('{PAGE_COUNTER}').textContent === 'Page clicks: 1'"),
            Duration::from_secs(5),
        )
        .await
        .expect("the counter counts the click");

        assert_no_console_error(page);
    })
    .await;
}
