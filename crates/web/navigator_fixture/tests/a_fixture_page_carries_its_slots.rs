//! The fixture's pages are served with the slots of their generated layout chain.

use fundamental_navigator_fixture::Fixture;
use reqwest::get;

async fn body(fixture: &Fixture, path: &str) -> String {
    let response = get(fixture.url(path)).await.expect("request sent");
    assert_eq!(response.status(), 200, "{path}");
    response.text().await.expect("text body")
}

/// The slot comments of `html` in document order, opening (`slot:`) and closing (`/slot:`).
fn slot_marks(html: &str) -> Vec<&str> {
    html.split("<!--")
        .skip(1)
        .filter_map(|rest| rest.split_once("-->").map(|(inner, _)| inner))
        .filter(|inner| inner.starts_with("slot:") || inner.starts_with("/slot:"))
        .collect()
}

#[tokio::test]
async fn a_page_sits_in_its_own_slot_inside_the_root_layouts() {
    let fixture = Fixture::start().await;
    let html = body(&fixture, "/").await;
    fixture.stop().await;

    let marks = slot_marks(&html);
    assert_eq!(marks.len(), 4, "{html}");
    let root = marks[0]
        .strip_prefix("slot:")
        .expect("the root layout's slot opens");
    let page = marks[1]
        .strip_prefix("slot:")
        .expect("the page's slot opens");
    assert_eq!(marks[2], format!("/slot:{page}"), "{html}");
    assert_eq!(marks[3], format!("/slot:{root}"), "{html}");

    let at = |text: &str| {
        html.find(text)
            .unwrap_or_else(|| panic!("no {text} in {html}"))
    };
    let (opens, closes) = (
        at(&format!("<!--slot:{page}-->")),
        at(&format!("<!--/slot:{page}-->")),
    );
    let heading = at("<h1>Home</h1>");
    assert!(
        opens < heading && heading < closes,
        "the page is in its slot: {html}"
    );
    let sidebar = at("<nav");
    assert!(
        sidebar < at(&format!("<!--slot:{root}-->")),
        "the shell is outside: {html}"
    );
}

#[tokio::test]
async fn two_pages_share_the_root_layouts_slot_and_differ_in_their_own() {
    let fixture = Fixture::start().await;
    let home = body(&fixture, "/").await;
    let second = body(&fixture, "/second").await;
    fixture.stop().await;

    let (home, second) = (slot_marks(&home), slot_marks(&second));
    assert_eq!(home[0], second[0]);
    assert_ne!(home[1], second[1]);
}
