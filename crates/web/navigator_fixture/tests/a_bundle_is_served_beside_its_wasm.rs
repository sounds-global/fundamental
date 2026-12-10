//! The fixture serves its island bundle where an app serves its own: the module, and its wasm
//! beside it.

use fundamental_navigator_fixture::Fixture;
use reqwest::header::CONTENT_TYPE;
use reqwest::{Response, get};

async fn fetch(fixture: &Fixture, path: &str) -> Response {
    let response = get(fixture.url(path)).await.expect("request sent");
    assert_eq!(response.status(), 200, "{path}");
    response
}

fn content_type(response: &Response) -> String {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

#[tokio::test]
async fn the_stand_in_is_served_as_a_module_with_an_empty_wasm_beside_it() {
    let fixture = Fixture::start().await;
    let module = fetch(&fixture, "/_fundamental/app.js").await;
    let wasm = fetch(&fixture, "/_fundamental/app_bg.wasm").await;
    let (module_type, wasm_type) = (content_type(&module), content_type(&wasm));
    let module = module.text().await.expect("the module");
    let wasm = wasm.bytes().await.expect("the wasm");
    fixture.stop().await;

    assert_eq!(module_type, "text/javascript; charset=utf-8");
    assert!(
        module.contains("= island(\"ShellCounter\");")
            && module.contains("= island(\"PageCounter\");"),
        "an export for each island: {module}"
    );
    assert_eq!(wasm_type, "application/wasm");
    assert!(wasm.is_empty(), "the stand-in has no wasm");
}
