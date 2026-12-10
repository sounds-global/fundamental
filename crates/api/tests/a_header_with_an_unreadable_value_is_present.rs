//! A request header whose value is not visible ASCII reaches the route as present, never as a
//! value, so a check for the header's presence answers as it would for any other value.

use fundamental_api::{ApiListener, ApiServer};
use fundamental_core::AnyError;
use fundamental_server::{HttpContext, Route, Router, ServerConfig, ServerListener};
use reqwest::header::HeaderValue;

const PROBED: &str = "Fundamental-Navigate";

async fn probe(context: HttpContext<()>) -> Result<String, AnyError> {
    Ok(format!(
        "present={} value={:?}",
        context.has_header(PROBED),
        context.header(PROBED)
    ))
}

async fn serve() -> ApiListener {
    let router = Router::<()>::new()
        .route(Route::html("/probe", probe))
        .expect("the route registers");
    ApiServer::new(
        ServerConfig::new("127.0.0.1:0".parse().expect("an ephemeral bind")),
        (),
        router,
    )
    .serve()
    .await
    .expect("binds an ephemeral port")
}

async fn probed_with(value: HeaderValue) -> String {
    let listener = serve().await;
    reqwest::Client::new()
        .get(format!("http://{}/probe", listener.local_addr()))
        .header(PROBED, value)
        .send()
        .await
        .expect("the server answers")
        .text()
        .await
        .expect("a body")
}

#[tokio::test]
async fn a_non_ascii_value_is_present_without_a_value() {
    let value = HeaderValue::from_bytes("é→ü".as_bytes()).expect("obs-text is a header value");
    assert_eq!(probed_with(value).await, "present=true value=None");
}

#[tokio::test]
async fn a_readable_value_is_present_with_its_value() {
    let value = HeaderValue::from_static("1");
    assert_eq!(probed_with(value).await, "present=true value=Some(\"1\")");
}
