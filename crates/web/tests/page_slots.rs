//! Slot keys as a page route's HTTP response carries them, for a hand-nested page.

#![cfg(not(target_arch = "wasm32"))]

use fundamental_web::prelude::*;
use fundamental_web::{
    HttpContext, Route, Router, ServerConfig, ServerListener, WebListener, WebServer, render_page,
    slot,
};
use reqwest::get;

/// Where each slot sits in [`keys`], outermost first.
const ROOT: usize = 0;
const SECTION: usize = 1;
const PAGE: usize = 2;

/// A page at `template`: the root layout's slot, around a nested layout's at `section`, around
/// the page's own, which applies at the whole template.
fn page(template: &'static str, section: &'static str) -> Route<()> {
    Route::html(template, move |ctx: HttpContext<()>| async move {
        let rendered = render_page(&ctx, || {
            let own = slot("page", template, view! { <p>"content"</p> });
            slot(
                "layout",
                "/",
                view! { <main>{slot("section", section, own)}</main> },
            )
        });
        Ok(rendered.body().to_owned())
    })
}

async fn start() -> WebListener {
    let router = Router::new()
        .route(page("/teams/{team}/{section}", "/teams/{team}"))
        .expect("unique route")
        .route(page("/docs/{*rest}", "/docs"))
        .expect("unique route");
    WebServer::new(ServerConfig::new(([127, 0, 0, 1], 0).into()), (), router)
        .serve()
        .await
        .expect("binds an ephemeral port")
}

async fn body(listener: &WebListener, path: &str) -> String {
    let url = format!("http://{}{path}", listener.local_addr());
    let response = get(&url).await.expect("request sent");
    assert_eq!(response.status(), 200, "{path}");
    response.text().await.expect("text body")
}

/// The keys of the page's opening slot comments, outermost first.
fn opening_keys(html: &str) -> Vec<String> {
    html.split("<!--slot:")
        .skip(1)
        .filter_map(|rest| rest.split_once("-->"))
        .map(|(key, _)| key.to_owned())
        .collect()
}

async fn keys(listener: &WebListener, path: &str) -> Vec<String> {
    let keys = opening_keys(&body(listener, path).await);
    assert_eq!(keys.len(), 3, "{path}");
    keys
}

#[tokio::test]
async fn the_query_string_changes_no_key() {
    let listener = start().await;

    let plain = keys(&listener, "/teams/acme/builds").await;
    assert_eq!(plain, keys(&listener, "/teams/acme/builds?sort=name").await);

    listener.stop().await.expect("stops cleanly");
}

#[tokio::test]
async fn the_root_layouts_key_is_the_same_under_every_team() {
    let listener = start().await;

    let acme = keys(&listener, "/teams/acme/builds").await;
    let zen = keys(&listener, "/teams/zen/builds").await;
    assert_eq!(acme[ROOT], zen[ROOT]);

    listener.stop().await.expect("stops cleanly");
}

#[tokio::test]
async fn a_layout_under_a_capture_has_a_key_per_team() {
    let listener = start().await;

    let acme = keys(&listener, "/teams/acme/builds").await;
    let zen = keys(&listener, "/teams/zen/builds").await;
    assert_ne!(acme[SECTION], zen[SECTION]);

    listener.stop().await.expect("stops cleanly");
}

#[tokio::test]
async fn a_layouts_key_is_shared_by_the_pages_below_its_prefix() {
    let listener = start().await;

    let builds = keys(&listener, "/teams/acme/builds").await;
    let members = keys(&listener, "/teams/acme/members").await;
    assert_eq!(builds[SECTION], members[SECTION]);
    assert_ne!(builds[PAGE], members[PAGE]);

    listener.stop().await.expect("stops cleanly");
}

#[tokio::test]
async fn a_catch_all_has_a_key_per_captured_path() {
    let listener = start().await;

    let setup = keys(&listener, "/docs/guide/setup").await;
    let deploy = keys(&listener, "/docs/guide/deploy").await;
    assert_ne!(setup[PAGE], deploy[PAGE]);

    listener.stop().await.expect("stops cleanly");
}

#[tokio::test]
async fn a_hostile_segment_adds_no_node_to_the_page() {
    let listener = start().await;

    // `-->`, `<script>alert(1)</script>` and `é世界`, as a browser sends them.
    for hostile in [
        "--%3E",
        "%3Cscript%3Ealert(1)%3C%2Fscript%3E",
        "%C3%A9%E4%B8%96%E7%95%8C",
    ] {
        let html = body(&listener, &format!("/teams/{hostile}/{hostile}")).await;
        let keys = opening_keys(&html);
        assert_eq!(keys.len(), 3, "{hostile}: {html}");
        assert!(
            keys.iter()
                .all(|key| key.len() == 16 && key.bytes().all(|byte| byte.is_ascii_hexdigit())),
            "{hostile}: {html}"
        );
        let (root, section, own) = (&keys[ROOT], &keys[SECTION], &keys[PAGE]);
        assert_eq!(
            html,
            format!(
                "<!--slot:{root}--><main><!--slot:{section}--><!--slot:{own}--><p>content</p>\
                 <!--/slot:{own}--><!--/slot:{section}--></main><!--/slot:{root}-->"
            ),
            "{hostile}"
        );
    }

    listener.stop().await.expect("stops cleanly");
}
