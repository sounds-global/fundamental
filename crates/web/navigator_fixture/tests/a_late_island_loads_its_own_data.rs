//! An island brought to life after the page's first walk loads its own data: it never reads
//! the resource data serialised into the first page, which belongs to that page's islands and
//! may be for another record.
//!
//! Served with the real island bundle: only real islands have resources.

use std::time::Duration;

use fundamental_navigator_fixture::{Fixture, Islands, in_the_browser_with};
use fundamental_test_browser::Page;

/// Puts the content of the page at `path` in place of this page's content, as a swap does,
/// and brings its islands to life through the bootstrap's entry for a swapped part. Every
/// name a `RecordName` island shows from then on is kept, in order, in `window.__shown`.
fn swap_in(path: &str) -> String {
    format!(
        "(async () => {{
            window.__shown = [];
            const main = document.querySelector('main');
            new MutationObserver(() => {{
                for (const name of main.querySelectorAll('.record-name')) {{
                    window.__shown.push(name.textContent);
                }}
            }}).observe(main, {{ subtree: true, childList: true, characterData: true }});
            const html = await (await fetch('{path}')).text();
            const part = new DOMParser().parseFromString(html, 'text/html').querySelector('main');
            main.replaceChildren(...part.childNodes);
            await window.__hydrateWithin(main);
            return true;
        }})()"
    )
}

/// Opens `path` and waits until its islands are alive, saying what the page declared and
/// logged when they never are.
async fn open(page: &Page, fixture: &Fixture, path: &str) {
    open_until(page, fixture, path, "complete").await;
}

/// Opens `path` and waits until the page declares its hydration `state`, saying what it
/// declared and logged when it never does.
async fn open_until(page: &Page, fixture: &Fixture, path: &str, state: &str) {
    const STATE: &str = "document.documentElement.dataset.hydration";
    page.goto(&fixture.url(path))
        .await
        .unwrap_or_else(|error| panic!("{path} does not load: {error}"));
    if let Err(error) = page
        .wait_for(&format!("{STATE} === '{state}'"), Duration::from_secs(15))
        .await
    {
        let declared: Option<String> = page.eval(STATE).await.unwrap_or_default();
        panic!(
            "hydration of {path} never became {state}, it is {declared:?}: {error}; console: {:?}",
            page.console()
        );
    }
}

/// Waits until the `RecordName` island shows `name`.
async fn shows(page: &Page, name: &str) {
    const SHOWN: &str = "document.querySelector('.record-name')?.textContent";
    if let Err(error) = page
        .wait_for(&format!("{SHOWN} === '{name}'"), Duration::from_secs(10))
        .await
    {
        let shown: Option<String> = page.eval(SHOWN).await.unwrap_or_default();
        panic!("the island never showed {name}, it shows {shown:?}: {error}");
    }
}

/// The requests the page made for a record's name, by path.
fn name_requests(page: &Page) -> Vec<String> {
    page.requests()
        .into_iter()
        .filter_map(|request| {
            request
                .url
                .split_once("/names/")
                .map(|(_, record)| format!("/names/{record}"))
        })
        .collect()
}

/// Fails when the page logged an error.
fn assert_no_console_error(page: &Page) {
    let console = page.console();
    assert!(
        console
            .iter()
            .all(|line| line.level != "error" && line.level != "exception"),
        "{console:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_load_shows_the_serialised_name_without_asking_for_it() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/records/ada").await;
        shows(page, "Ada Lovelace").await;

        assert_eq!(name_requests(page), Vec::<String>::new());
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_island_put_in_after_the_first_walk_asks_for_its_own_record() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        // Its first load leaves a value serialised for Ada unread, in the very place the next
        // island's resource would look.
        open(page, fixture, "/records/unfinished").await;
        shows(page, "Ada Lovelace").await;

        let swapped: bool = page
            .eval(&swap_in("/records/grace"))
            .await
            .expect("the other record's content is put in and brought to life");
        assert!(swapped);
        shows(page, "Grace Hopper").await;

        assert_eq!(name_requests(page), ["/names/grace"]);
        let shown: Vec<String> = page
            .eval("window.__shown")
            .await
            .expect("reads what the island showed");
        assert!(
            !shown.iter().any(|name| name == "Ada Lovelace"),
            "the late island showed the first page's record: {shown:?}"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_island_put_in_after_a_first_walk_that_failed_asks_for_its_own_record() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        // Its first walk stops at an island that throws, before the second of Ada's names, so
        // the value serialised for that one is left unread where the next island would look.
        open_until(page, fixture, "/records/failing", "failed").await;
        shows(page, "Ada Lovelace").await;

        let swapped: bool = page
            .eval(&swap_in("/records/grace"))
            .await
            .expect("the other record's content is put in and brought to life");
        assert!(swapped);
        shows(page, "Grace Hopper").await;

        assert_eq!(name_requests(page), ["/names/grace"]);
        let shown: Vec<String> = page
            .eval("window.__shown")
            .await
            .expect("reads what the island showed");
        assert!(
            !shown.iter().any(|name| name == "Ada Lovelace"),
            "the late island showed the first page's record: {shown:?}"
        );
        let console = page.console();
        assert!(
            console
                .iter()
                .any(|line| line.text.contains("island hydration failed")),
            "the failed walk is reported: {console:?}"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_island_put_in_on_a_page_with_no_serialised_data_asks_for_its_record() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/second").await;

        let swapped: bool = page
            .eval(&swap_in("/records/grace"))
            .await
            .expect("the record's content is put in and brought to life");
        assert!(swapped);
        shows(page, "Grace Hopper").await;

        assert_eq!(name_requests(page), ["/names/grace"]);
        assert_no_console_error(page);
    })
    .await;
}
