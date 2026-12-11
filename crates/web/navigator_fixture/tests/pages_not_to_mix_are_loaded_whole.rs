//! The navigator never mixes two pages that do not belong together: another build, another
//! language or text direction, another stylesheet or script in the head, and a click while the
//! islands are still starting are each a normal full page load, and the person sees the old page
//! and then the new document, never half of each.

use fundamental_navigator_fixture::{
    Fixture, assert_no_console_error, follow, in_development, in_the_browser, literal,
    mark_the_window, open, requests_since, the_window_stayed,
};
use fundamental_test_browser::{ConsoleLine, Page, ResourceType};

/// What the old page writes to the console when anything of it changes or any island of its
/// bundle is brought to life or disposed after a click.
const OLD_PAGE: &str = "old page:";

/// A link of `/links`, the address it goes to and the heading of the page there.
type Link = (&'static str, &'static str, &'static str);

/// The link to `/second`, a page of the app.
const TO_SECOND: Link = ("#same-app", "/second?from=links", "Second");

/// The link to `/redeployed`, an answer of another build.
const TO_REDEPLOYED: Link = ("#redeployed", "/redeployed", "Redeployed");

/// The link to `/dutch`, an answer in another language.
const TO_DUTCH: Link = ("#dutch", "/dutch", "Nederlands");

/// The link to `/styled`, a page with a stylesheet of its own.
const TO_STYLED: Link = ("#styled", "/styled", "Styled");

/// Makes the page on screen name another build than the next page does.
const ANOTHER_BUILD: &str = "(() => { document.head.querySelector(\"meta[name='fundamental-build']\").content = 'the-last-release'; return true; })()";

/// Makes the page on screen read right to left.
const RIGHT_TO_LEFT: &str = "(() => { document.documentElement.dir = 'rtl'; return true; })()";

/// Gives the page on screen a script of its own in the head, which the next page lacks.
const EXTRA_SCRIPT: &str = "(() => { const script = document.createElement('script'); \
    script.textContent = 'window.__extra = true;'; document.head.append(script); return true; })()";

/// Starts watching the page on screen: every change to its document, and every call of its
/// island bootstrap's hooks, writes a line starting with [`OLD_PAGE`] to the console, which the
/// browser keeps when the document is replaced.
async fn watch_the_old_page(page: &Page) {
    let watched: bool = page
        .eval(&format!(
            "(() => {{ \
               for (const name of ['__hydrateWithin', '__disposeWithin']) {{ \
                 const hook = window[name]; \
                 if (typeof hook !== 'function') return false; \
                 window[name] = (...args) => {{ console.info({prefix} + ' ' + name); return hook(...args); }}; \
               }} \
               new MutationObserver(() => console.info({prefix} + ' changed')).observe(document, \
                 {{ subtree: true, childList: true, attributes: true, characterData: true }}); \
               return true; }})()",
            prefix = literal(OLD_PAGE)
        ))
        .await
        .expect("the old page is watched");
    assert!(
        watched,
        "the page defines the island bootstrap's hooks, so a bundle brought to life would be seen"
    );
}

/// The lines the old page wrote after it was watched.
fn what_the_old_page_did(page: &Page) -> Vec<ConsoleLine> {
    page.console()
        .into_iter()
        .filter(|line| line.text.starts_with(OLD_PAGE))
        .collect()
}

/// The lines the navigator wrote to the console.
fn the_navigators_lines(page: &Page) -> Vec<ConsoleLine> {
    page.console()
        .into_iter()
        .filter(|line| line.text.contains("fundamental:"))
        .collect()
}

/// Whether the page made a document request, after its first `before`, for an address that ends
/// with `path`.
fn requested_the_document(page: &Page, before: usize, path: &str) -> bool {
    requests_since(page, before)
        .iter()
        .any(|request| request.resource == ResourceType::Document && request.url.ends_with(path))
}

/// Opens `/links`, lets `prepare` change the page on screen, clicks `link` and waits for the page
/// headed as it says. Checks that it came by a full page load of its address in a new window, and
/// that the old page was never touched.
async fn loaded_whole(
    page: &Page,
    fixture: &Fixture,
    prepare: &str,
    (selector, path, heading): Link,
) {
    open(page, fixture, "/links").await;
    if !prepare.is_empty() {
        let _: bool = page.eval(prepare).await.expect("the page is prepared");
    }
    watch_the_old_page(page).await;
    mark_the_window(page).await;
    let before = page.requests().len();
    follow(page, selector, heading).await;
    assert!(
        requested_the_document(page, before, path),
        "{:?}",
        requests_since(page, before)
    );
    assert!(!the_window_stayed(page).await, "the page was loaded whole");
    let seen = what_the_old_page_did(page);
    assert!(seen.is_empty(), "the old page was left as it was: {seen:?}");
}

/// Checks that the navigator wrote one line, which contains `reason`.
fn wrote_one_line_naming(page: &Page, reason: &str) {
    let lines = the_navigators_lines(page);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].text.contains(reason), "{lines:?}");
}

/// What makes `data-hydration` read `state`.
fn hydration_reads(state: &str) -> String {
    format!(
        "(() => {{ document.documentElement.setAttribute('data-hydration', {}); return true; }})()",
        literal(state)
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_of_another_build_is_loaded_whole_and_runs_no_island_of_the_old_bundle() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, "", TO_REDEPLOYED).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_of_the_same_build_is_still_a_swap() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        mark_the_window(page).await;
        follow(page, TO_SECOND.0, TO_SECOND.2).await;
        assert!(the_window_stayed(page).await, "the content was swapped");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_release_the_next_click_loads_the_new_version_whole() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        // The page on screen came from the build before: it names another than the server now.
        loaded_whole(page, fixture, ANOTHER_BUILD, TO_SECOND).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_in_another_language_is_loaded_whole() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, "", TO_DUTCH).await;
        let language: String = page
            .eval("document.documentElement.lang")
            .await
            .expect("the language");
        assert_eq!(language, "nl");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_in_another_text_direction_is_loaded_whole() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, RIGHT_TO_LEFT, TO_SECOND).await;
        let direction: String = page
            .eval("document.documentElement.dir")
            .await
            .expect("the direction");
        assert_eq!(direction, "", "the new document wrote none");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_with_a_stylesheet_of_its_own_is_loaded_whole() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, "", TO_STYLED).await;
        let linked: bool = page
            .eval("document.head.querySelector(\"link[rel='stylesheet'][href='/styled.css']\") !== null")
            .await
            .expect("the head");
        assert!(linked, "the new document links its stylesheet");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_with_a_script_the_answer_lacks_is_loaded_whole() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, EXTRA_SCRIPT, TO_SECOND).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_data_block_in_the_head_is_no_script_that_can_run() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/described").await;
        mark_the_window(page).await;
        follow(page, "#redescribed", "Redescribed").await;
        assert!(the_window_stayed(page).await, "the content was swapped");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_the_live_reload_swapped_a_stylesheet_a_page_of_the_same_stylesheets_is_a_swap() {
    in_development(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/described").await;
        // What the development live reload does to every same-origin stylesheet of the page.
        let swapped: u32 = page
            .eval(
                "(() => { let swapped = 0; \
                 for (const link of document.querySelectorAll('link[rel=\"stylesheet\"]')) { \
                   const url = new URL(link.href, location.href); \
                   url.searchParams.set('v', '1234567890'); link.href = url.href; swapped += 1; } \
                 return swapped; })()",
            )
            .await
            .expect("the stylesheets are swapped");
        assert!(swapped > 0, "the page links a stylesheet");
        mark_the_window(page).await;
        follow(page, "#redescribed", "Redescribed").await;
        assert!(the_window_stayed(page).await, "the content was swapped");
        let lines = the_navigators_lines(page);
        assert!(lines.is_empty(), "{lines:?}");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_while_the_islands_are_starting_is_the_browsers_page_load() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, &hydration_reads("pending"), TO_SECOND).await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_after_the_islands_failed_is_the_browsers_page_load() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, &hydration_reads("failed"), TO_SECOND).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn in_development_another_build_writes_one_line_naming_it() {
    in_development(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, "", TO_REDEPLOYED).await;
        wrote_one_line_naming(page, "another build");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn in_development_another_language_writes_one_line_naming_it() {
    in_development(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, "", TO_DUTCH).await;
        wrote_one_line_naming(page, "another language");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn in_development_another_text_direction_writes_one_line_naming_it() {
    in_development(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, RIGHT_TO_LEFT, TO_SECOND).await;
        wrote_one_line_naming(page, "another text direction");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn in_development_another_stylesheet_writes_one_line_naming_it() {
    in_development(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, "", TO_STYLED).await;
        wrote_one_line_naming(page, "stylesheet or a script");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn in_development_a_click_while_the_islands_start_writes_one_line_naming_it() {
    in_development(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, &hydration_reads("pending"), TO_SECOND).await;
        wrote_one_line_naming(page, "hydration of the page is pending");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn outside_development_another_build_writes_no_line() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        loaded_whole(page, fixture, "", TO_REDEPLOYED).await;
        let lines = the_navigators_lines(page);
        assert!(lines.is_empty(), "{lines:?}");
    })
    .await;
}
