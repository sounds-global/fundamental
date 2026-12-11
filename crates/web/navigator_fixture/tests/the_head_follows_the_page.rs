//! The head follows the page: after a navigation the description, the canonical link, the
//! alternate links, the social tags and the structured data are the new page's, and every other
//! node of the head is the one it was.

use std::time::Duration;

use fundamental_navigator_fixture::{Fixture, assert_no_console_error, in_the_browser, open};
use fundamental_test_browser::Page;

/// How long a navigation has to show its page.
const UNTIL_SHOWN: Duration = Duration::from_secs(15);

/// What `/redescribed` writes in its description and its structured data: markup that would
/// run, were a head value ever read as HTML.
const MARKUP: &str = "</title><script>window.__ran = true;</script>";

/// The head's page values, as a selector: the description, the canonical link, the alternate
/// links, the social tags (Open Graph on `property`, Twitter on `name`) and the structured data.
const VALUES: &str = "meta[name='description'], link[rel='canonical'], link[rel='alternate'], \
                      meta[property], meta[name^='twitter:'], \
                      script[type='application/ld+json']";

/// `text` as a script's string literal.
fn literal(text: &str) -> String {
    serde_json::to_string(text).expect("a string as JSON")
}

/// Clicks the link `selector` and waits until the page's heading reads `heading`.
async fn follow(page: &Page, selector: &str, heading: &str) {
    page.click(selector).await.expect("the link is clicked");
    page.wait_for(
        &format!(
            "document.querySelector('h1')?.textContent === {}",
            literal(heading)
        ),
        UNTIL_SHOWN,
    )
    .await
    .expect("the new page is shown");
}

/// The page values in the head, each as its tag, its attributes and its text, sorted: two heads
/// hold the same values, each as often, when these are equal.
async fn values(page: &Page) -> Vec<String> {
    let mut values: Vec<String> = page
        .eval(&format!(
            "Array.from(document.head.querySelectorAll({}), (element) => \
               [element.localName] \
                 .concat(Array.from(element.attributes, (a) => `${{a.name}}=${{a.value}}`).sort()) \
                 .concat([element.textContent]) \
                 .join(' '))",
            literal(VALUES)
        ))
        .await
        .expect("the head's values are read");
    values.sort();
    values
}

/// What the first element in the head `selector` matches holds in its attribute `name`.
async fn head_attribute(page: &Page, selector: &str, name: &str) -> Option<String> {
    page.eval(&format!(
        "document.head.querySelector({})?.getAttribute({}) ?? null",
        literal(selector),
        literal(name)
    ))
    .await
    .expect("the head is read")
}

/// The head's values on a page load of `path`.
async fn loaded_values(page: &Page, fixture: &Fixture, path: &str) -> Vec<String> {
    open(page, fixture, path).await;
    values(page).await
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_link_the_heads_values_are_the_new_pages() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        let expected = loaded_values(page, fixture, "/redescribed").await;
        open(page, fixture, "/described").await;
        assert_ne!(values(page).await, expected, "the two pages differ");
        follow(page, "#redescribed", "Redescribed").await;
        assert_eq!(values(page).await, expected);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_value_the_new_page_lacks_goes_and_one_only_it_has_comes() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/described").await;
        follow(page, "#redescribed", "Redescribed").await;
        assert_eq!(
            head_attribute(page, "meta[name='twitter:card']", "content").await,
            None
        );
        assert_eq!(
            head_attribute(page, "link[hreflang='x-default']", "href").await,
            None
        );
        assert_eq!(
            head_attribute(page, "meta[property='og:image']", "content").await,
            Some("https://example.test/redescribed.png".to_owned())
        );
        assert_eq!(
            head_attribute(page, "link[hreflang='de']", "href").await,
            Some("https://example.test/de/redescribed".to_owned())
        );
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn several_navigations_leave_no_duplicate() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        let redescribed = loaded_values(page, fixture, "/redescribed").await;
        let described = loaded_values(page, fixture, "/described").await;
        follow(page, "#redescribed", "Redescribed").await;
        assert_eq!(values(page).await, redescribed);
        follow(page, "#described", "Described").await;
        assert_eq!(values(page).await, described);
        follow(page, "#redescribed", "Redescribed").await;
        assert_eq!(values(page).await, redescribed);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn everything_else_in_the_head_keeps_its_nodes() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/described").await;
        let others = format!(
            "Array.from(document.head.children).filter((element) => !element.matches({}))",
            literal(VALUES)
        );
        let marked: u32 = page
            .eval(&format!(
                "(() => {{ const others = {others}; \
                   others.forEach((element) => {{ element.__mark = 'kept'; }}); \
                   return others.length; }})()"
            ))
            .await
            .expect("the head's other nodes are marked");
        let stylesheet: bool = page
            .eval("document.head.querySelector(\"link[rel='stylesheet'][href='/heads.css']\") !== null")
            .await
            .expect("the head is read");
        assert!(stylesheet, "the page links its stylesheet");
        follow(page, "#redescribed", "Redescribed").await;
        let (count, kept): (u32, bool) = page
            .eval(&format!(
                "(() => {{ const others = {others}; \
                   return [others.length, others.every((element) => element.__mark === 'kept')]; }})()"
            ))
            .await
            .expect("the head's other nodes are read");
        assert_eq!(count, marked, "no node was added or removed");
        assert!(kept, "every other node is the node it was");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_value_with_markup_in_it_shows_as_text() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/described").await;
        follow(page, "#redescribed", "Redescribed").await;
        assert_eq!(
            head_attribute(page, "meta[name='description']", "content").await,
            Some(MARKUP.to_owned())
        );
        let title: String = page.eval("document.title").await.expect("the title");
        assert_eq!(title, "Redescribed");
        let ran: bool = page
            .eval("window.__ran === true")
            .await
            .expect("the window is read");
        assert!(!ran, "no markup of the head ran");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn structured_data_arrives_as_a_data_block_and_never_runs() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/described").await;
        let scripts = "Array.from(document.head.querySelectorAll('script'), \
                       (script) => script.type).sort()";
        let before: Vec<String> = page.eval(scripts).await.expect("the head's scripts");
        follow(page, "#redescribed", "Redescribed").await;
        let after: Vec<String> = page.eval(scripts).await.expect("the head's scripts");
        assert_eq!(after, before, "only a data block took the place of one");
        let name: String = page
            .eval(
                "JSON.parse(document.head.querySelector(\"script[type='application/ld+json']\").textContent).name",
            )
            .await
            .expect("the structured data is read");
        assert_eq!(name, MARKUP);
        let ran: bool = page
            .eval("window.__ran === true")
            .await
            .expect("the window is read");
        assert!(!ran, "the structured data did not run");
        assert_no_console_error(page);
    })
    .await;
}
