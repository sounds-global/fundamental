//! A fixture page opened in the headless browser comes to life, its islands parents first.

use fundamental_navigator_fixture::{Fixture, assert_no_console_error, in_the_browser, open};
use fundamental_test_browser::{Page, SeenRequest};

/// Opens the first page and waits until its islands are live.
async fn open_the_first_page(page: &Page, fixture: &Fixture) {
    open(page, fixture, "/").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_page_is_hydrated_and_its_navigation_idle() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open_the_first_page(page, fixture).await;
        let navigation: String = page
            .eval("document.documentElement.dataset.navigation")
            .await
            .expect("reads the root element");
        assert_eq!(navigation, "idle");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_shells_island_and_the_pages_come_to_life_in_document_order() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open_the_first_page(page, fixture).await;
        let hydrated: Vec<String> = page
            .eval("window.__standIn.hydrated")
            .await
            .expect("reads the stand-in's record");
        assert_eq!(hydrated, ["ShellCounter", "ShellAddress", "PageCounter"]);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_page_loads_without_an_error_or_a_failed_request() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open_the_first_page(page, fixture).await;
        assert_no_console_error(page);
        let requests = page.requests();
        assert!(
            requests
                .iter()
                .any(|request| request.url.contains("/_fundamental/navigator.js")),
            "{requests:?}"
        );
        assert!(!requests.iter().any(SeenRequest::failed), "{requests:?}");
    })
    .await;
}
