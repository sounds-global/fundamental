//! A fixture page served with the real island bundle: its counter island, hydrated from wasm,
//! counts a click.

use std::time::Duration;

use fundamental_navigator_fixture::{Fixture, Islands, in_the_browser_with};
use fundamental_test_browser::Page;

const HYDRATED: &str = "document.documentElement.dataset.hydration === 'complete'";

/// The page's own counter, in the content beside the shell.
const PAGE_COUNTER: &str = "main button";

#[tokio::test(flavor = "multi_thread")]
async fn a_real_counter_island_counts_a_click_without_a_console_error() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        page.goto(&fixture.url("/"))
            .await
            .expect("the first page loads");
        page.wait_for(HYDRATED, Duration::from_secs(15))
            .await
            .expect("hydration completes");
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

        let console = page.console();
        assert!(
            console
                .iter()
                .all(|line| line.level != "error" && line.level != "exception"),
            "{console:?}"
        );
    })
    .await;
}
