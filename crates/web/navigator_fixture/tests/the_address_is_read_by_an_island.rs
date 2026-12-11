//! A shell island reads the address of the page on screen, reactively: the address a first load
//! shows, the one a link or Back shows, and never one the navigator handed to a full page load.
//!
//! The fixture's shell holds `ShellAddress`, which shows the address and has a menu that closes
//! whenever the address changes. The tests run with the real island bundle.

use fundamental_navigator_fixture::{
    Fixture, Islands, UNTIL_SHOWN, assert_no_console_error, follow, in_the_browser_with, literal,
    mark, marked, open, shows,
};
use fundamental_test_browser::Page;

const ADDRESS: &str = ".shell-address";
const MENU: &str = ".shell-menu";

/// Waits until the island shows `address`, failing with what it shows.
async fn reads(page: &Page, address: &str) {
    let read = format!(
        "document.querySelector({})?.textContent ?? null",
        literal(ADDRESS)
    );
    if let Err(error) = page
        .wait_for(&format!("{read} === {}", literal(address)), UNTIL_SHOWN)
        .await
    {
        let shown: Option<String> = page.eval(&read).await.unwrap_or_default();
        panic!("the island never read {address:?}, it reads {shown:?}: {error}");
    }
}

/// Whether the island's menu is open.
async fn menu_is_open(page: &Page) -> bool {
    page.eval("document.querySelector('.shell-menu-items').hidden === false")
        .await
        .expect("the menu is read")
}

/// Lets `milliseconds` pass in the page.
async fn pause(page: &Page, milliseconds: u32) {
    let _: bool = page
        .eval(&format!(
            "new Promise((done) => setTimeout(() => done(true), {milliseconds}))"
        ))
        .await
        .expect("the page waits");
}

/// Whether the page has made a request for an address that ends in `ending`.
fn asked_for(page: &Page, ending: &str) -> bool {
    page.requests()
        .iter()
        .any(|request| request.url.ends_with(ending))
}

/// Waits until the page has made a request for an address that ends in `ending`.
async fn until_asked_for(page: &Page, ending: &str) {
    for _ in 0..100 {
        if asked_for(page, ending) {
            return;
        }
        pause(page, 50).await;
    }
    panic!("no request for {ending}");
}

/// Goes back one entry and waits for the page whose heading is `heading`.
async fn back_to(page: &Page, heading: &str) {
    let _: bool = page
        .eval("(() => { history.back(); return true; })()")
        .await
        .expect("history goes back");
    shows(page, heading).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn on_a_first_load_the_island_reads_the_pages_address() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada?tab=files").await;
        reads(page, "/people/ada?tab=files").await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_renders_the_island_with_the_requests_address() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada?tab=files").await;
        let served: Option<String> = page
            .eval(
                "fetch(location.href).then((answer) => answer.text()).then((html) => \
                 (html.match(/class=\"shell-address\">([^<]*)</) ?? [])[1] ?? null)",
            )
            .await
            .expect("the page is fetched");
        assert_eq!(served.as_deref(), Some("/people/ada?tab=files"));
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_island_reads_the_new_address_after_a_link_and_after_back_in_the_same_instance() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        reads(page, "/people/ada").await;
        mark(page, "nav leptos-island:has(.shell-address)").await;
        follow(page, ".list a[href='/people/grace']", "Grace Hopper").await;
        reads(page, "/people/grace").await;
        follow(page, "nav a[href='/teams/acme']", "The work of acme").await;
        reads(page, "/teams/acme").await;
        back_to(page, "Grace Hopper").await;
        reads(page, "/people/grace").await;
        assert!(
            marked(page, "nav leptos-island:has(.shell-address)").await,
            "the island is the same instance"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_menu_closes_when_the_address_changes() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        reads(page, "/people/ada").await;
        page.click(MENU).await.expect("the menu button is clicked");
        assert!(menu_is_open(page).await, "the menu opens");
        follow(page, "nav a[href='/teams/acme']", "The work of acme").await;
        reads(page, "/teams/acme").await;
        assert!(!menu_is_open(page).await, "the menu closed");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_fetched_ahead_leaves_the_address_as_it_was() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/people/ada").await;
        reads(page, "/people/ada").await;
        let _: bool = page
            .eval(
                "(() => { document.querySelector(\".list a[href='/people/grace']\") \
                 .dispatchEvent(new PointerEvent('pointerover', \
                 { bubbles: true, pointerType: 'mouse' })); return true; })()",
            )
            .await
            .expect("the pointer rests on the link");
        // Wait until the navigator has asked for the page ahead, then give the island time.
        until_asked_for(page, "/people/grace").await;
        pause(page, 500).await;
        assert!(
            asked_for(page, "/people/grace"),
            "the page was fetched ahead"
        );
        reads(page, "/people/ada").await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_navigation_handed_to_a_full_page_load_leaves_the_address_as_it_was() {
    in_the_browser_with(Islands::Real, async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        reads(page, "/links").await;
        // At the end of the navigation, once the island has had its microtasks, write what it
        // shows to the tab's storage: a full page load drops the console of the page it leaves.
        let _: bool = page
            .eval(
                "(() => { sessionStorage.setItem('said', '[]'); \
                 document.addEventListener('fundamental:navigation', (event) => { \
                 if (event.detail.state === 'idle') { queueMicrotask(() => { \
                 const said = JSON.parse(sessionStorage.getItem('said')); \
                 said.push('address at the load: ' + \
                 document.querySelector('.shell-address').textContent); \
                 sessionStorage.setItem('said', JSON.stringify(said)); }); } \
                 }); return true; })()",
            )
            .await
            .expect("the listener is added");
        // Another root layout: the navigator hands this link to a full page load.
        page.click("#apart").await.expect("the link is clicked");
        shows(page, "Apart").await;
        let json: String = page
            .eval("sessionStorage.getItem('said')")
            .await
            .expect("what the island showed is read");
        let said: Vec<String> = serde_json::from_str(&json).expect("it is a list");
        assert_eq!(said, ["address at the load: /links"]);
    })
    .await;
}
