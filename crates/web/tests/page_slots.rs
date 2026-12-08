//! Slot keys as a page route's HTTP response carries them, for a hand-nested page.

#![cfg(not(target_arch = "wasm32"))]

use fundamental_web::prelude::*;
use fundamental_web::{
    HttpContext, Route, Router, ServerConfig, ServerListener, WebListener, WebServer, render_page,
    slot,
};

/// A page at `template`: the root layout's slot around the page's own, which applies at it.
fn page(template: &'static str) -> Route<()> {
    Route::html(template, move |ctx: HttpContext<()>| async move {
        let rendered = render_page(&ctx, || {
            slot(
                "layout",
                "/",
                view! { <main>{slot("page", template, view! { <p>"content"</p> })}</main> },
            )
        });
        Ok(rendered.body().to_owned())
    })
}

async fn start() -> WebListener {
    let router = Router::new()
        .route(page("/teams/{team}/{section}"))
        .expect("unique route")
        .route(page("/docs/{*rest}"))
        .expect("unique route");
    WebServer::new(ServerConfig::new(([127, 0, 0, 1], 0).into()), (), router)
        .serve()
        .await
        .expect("binds an ephemeral port")
}

/// The keys of the page's opening slot comments, outermost first.
async fn keys(listener: &WebListener, path: &str) -> Vec<String> {
    let url = format!("http://{}{path}", listener.local_addr());
    let response = reqwest::get(&url).await.expect("request sent");
    assert_eq!(response.status(), 200, "{path}");
    let html = response.text().await.expect("text body");
    html.split("<!--slot:")
        .skip(1)
        .filter_map(|rest| rest.split_once("-->"))
        .map(|(key, _)| key.to_owned())
        .collect()
}

#[tokio::test]
async fn a_slot_key_follows_what_the_request_captured() {
    let listener = start().await;

    let acme = keys(&listener, "/teams/acme/builds").await;
    assert_eq!(acme.len(), 2);
    assert_eq!(acme, keys(&listener, "/teams/acme/builds?sort=name").await);
    let zen = keys(&listener, "/teams/zen/builds").await;
    assert_eq!(acme[0], zen[0], "the root layout captures nothing");
    assert_ne!(acme[1], zen[1]);

    let setup = keys(&listener, "/docs/guide/setup").await;
    assert_ne!(setup[1], keys(&listener, "/docs/guide/deploy").await[1]);

    listener.stop().await.expect("stops cleanly");
}
