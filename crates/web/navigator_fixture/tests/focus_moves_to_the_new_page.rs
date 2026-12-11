//! Focus moves to the new page after a swap, so a keyboard user's next Tab starts in the new
//! content and a screen reader reads the new page's heading: to the field that asks for it with
//! `autofocus`, else to the content's first heading, else to the element that holds the content.
//! The page does not scroll for it, and the navigator adds no element to announce the page.

use fundamental_navigator_fixture::{
    Fixture, UNTIL_SHOWN, assert_no_console_error, follow, in_the_browser, open, step,
};
use fundamental_test_browser::Page;
use serde_json::Value;

/// The element that has focus, as `[tag, id, text]`.
async fn focused(page: &Page) -> (String, String, String) {
    page.eval(
        "(() => { const element = document.activeElement; \
         return [element.localName, element.id, element.textContent.trim()]; })()",
    )
    .await
    .expect("the focused element")
}

/// Asserts that the heading reading `heading` has focus.
async fn the_heading_is_focused(page: &Page, heading: &str) {
    let (tag, _, text) = focused(page).await;
    assert_eq!((tag.as_str(), text.as_str()), ("h1", heading));
}

/// How far down the window is scrolled, in whole pixels.
async fn window_offset(page: &Page) -> i64 {
    page.eval("Math.round(window.scrollY)")
        .await
        .expect("the scroll offset")
}

/// Whether the console holds an info line that contains `message`.
fn logged(page: &Page, message: &str) -> bool {
    page.console()
        .iter()
        .any(|line| line.level == "info" && line.text.contains(message))
}

/// How many elements the page has outside its content, and how many announce what changes.
async fn elements_around_the_content(page: &Page) -> (u32, u32) {
    page.eval(
        "[document.body.querySelectorAll('*').length \
           - document.querySelector('main').querySelectorAll('*').length, \
         document.querySelectorAll('[aria-live], [role=status], [role=alert], [role=log]').length]",
    )
    .await
    .expect("the elements are counted")
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_link_focus_is_on_the_new_heading() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        the_heading_is_focused(page, "Second").await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_screen_reader_is_given_the_new_heading_focused() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/second']", "Second").await;
        let tree = page
            .accessibility_tree()
            .await
            .expect("the accessibility tree");
        // The document itself is focused whenever the page has focus; what is asked is which
        // node inside it is.
        let focused: Vec<_> = tree
            .iter()
            .filter(|node| node.role != "RootWebArea")
            .filter(|node| node.property("focused") == Some(&Value::Bool(true)))
            .map(|node| (node.role.as_str(), node.name.as_str()))
            .collect();
        assert_eq!(focused, [("heading", "Second")], "{tree:?}");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_heading_takes_focus_without_scrolling_the_page() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/long").await;
        let _: bool = page
            .eval(
                "(() => { document.querySelector('#onward')\
                 .scrollIntoView({ block: 'center', behavior: 'instant' }); return true; })()",
            )
            .await
            .expect("the page scrolls to its link");
        let left = window_offset(page).await;
        assert!(left > 0, "the page is scrolled down to its link");
        follow(page, "#onward", "Longer").await;
        step(page, "back", "Long").await;
        the_heading_is_focused(page, "Long").await;
        assert_eq!(
            window_offset(page).await,
            left,
            "the page stays where it was left"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_link_a_heading_below_the_window_takes_focus_where_it_is() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        follow(page, "#lowered", "Lowered").await;
        let below: bool = page
            .eval("document.querySelector('h1').getBoundingClientRect().top > window.innerHeight")
            .await
            .expect("the heading is measured");
        assert!(below, "the heading starts below the window");
        the_heading_is_focused(page, "Lowered").await;
        assert_eq!(
            window_offset(page).await,
            0,
            "the page stays at the top, where the link put it"
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tab_from_the_heading_reaches_the_new_content() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/links']", "Links").await;
        the_heading_is_focused(page, "Links").await;
        page.press("Tab").await.expect("Tab is pressed");
        let (_, id, _) = focused(page).await;
        assert_eq!(id, "same-app", "the first link of the content");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_field_with_autofocus_gets_focus_instead() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        follow(page, "#ready", "Ready").await;
        let (tag, id, _) = focused(page).await;
        assert_eq!((tag.as_str(), id.as_str()), ("input", "name"));
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_field_with_autofocus_that_cannot_take_it_leaves_focus_to_the_heading() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        follow(page, "#closed", "Closed").await;
        the_heading_is_focused(page, "Closed").await;
        assert!(
            logged(
                page,
                "the element with autofocus cannot take focus; focus goes to the heading."
            ),
            "{:?}",
            page.console()
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn content_without_a_heading_puts_focus_on_what_holds_it() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/links").await;
        page.click("#untitled").await.expect("the link is clicked");
        page.wait_for("document.querySelector('.untitled') !== null", UNTIL_SHOWN)
            .await
            .expect("the page is shown");
        let (tag, _, _) = focused(page).await;
        assert_eq!(tag, "main");
        assert!(
            logged(page, "the new content has no h1; focus goes to the holder."),
            "{:?}",
            page.console()
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_and_forward_move_focus_to_the_heading_too() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        follow(page, "nav a[href='/links']", "Links").await;
        follow(page, "#same-app", "Second").await;
        step(page, "back", "Links").await;
        the_heading_is_focused(page, "Links").await;
        step(page, "forward", "Second").await;
        the_heading_is_focused(page, "Second").await;
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_navigator_adds_no_element_to_announce_the_page() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/").await;
        let before = elements_around_the_content(page).await;
        assert_eq!(before.1, 0, "the page has no live region of its own");
        follow(page, "nav a[href='/second']", "Second").await;
        follow(page, "nav a[href='/links']", "Links").await;
        assert_eq!(elements_around_the_content(page).await, before);
    })
    .await;
}
