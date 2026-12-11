//! A page request carrying the navigation request header is answered with a navigation render:
//! the same document, fully resolved, with nothing that must run in the browser to assemble it.
#![cfg(all(feature = "ssr", not(target_arch = "wasm32")))]

use std::path::Path;

use fundamental_core::AnyError;
use fundamental_macros::{Error, action, mount_actions};
use fundamental_server::{
    HttpContext, INTERNAL_CSP_NONCE_HEADER, Method, Route, ServerError, ServerRequest,
    ServerResponse, StaticAsset,
};
use fundamental_web::prelude::*;
use fundamental_web::{
    BUILD_HEADER, BUILD_META, BuildName, NAVIGATE_HEADER, NAVIGATION_RENDER,
    NAVIGATION_RENDER_HEADER, PageContext, PageRoute, PolicyChain, Refused, Router, render_page,
};

#[action(GET, "/api/project", reactive(query))]
async fn project(_ctx: HttpContext<()>) -> Result<String, AnyError> {
    tokio::task::yield_now().await;
    Ok("Held project".to_owned())
}

#[action(GET, "/api/members", reactive(query))]
async fn members(_ctx: HttpContext<()>) -> Result<String, AnyError> {
    Err(ServerError::Unauthenticated("no session".to_owned()).into())
}

#[derive(Debug, Error)]
enum ProjectError {
    #[error(code = "PROJECT_403", message = "Not yours", status = 403)]
    NotYours,
}

#[action(GET, "/api/theirs", reactive(query))]
async fn theirs(_ctx: HttpContext<()>) -> Result<String, AnyError> {
    Err(ProjectError::NotYours.into())
}

#[action(GET, "/api/broken", reactive(query))]
async fn broken(_ctx: HttpContext<()>) -> Result<String, AnyError> {
    Err(ServerError::internal("the store is down").into())
}

mount_actions! { Project, Members, Theirs, Broken }

/// An island whose resource is not blocking: a page load sends its fallback first.
#[island]
fn Activity() -> impl IntoView {
    let activity = Resource::new(
        || (),
        |_| async {
            tokio::task::yield_now().await;
            tokio::task::yield_now().await;
            "Recent activity".to_owned()
        },
    );
    view! {
        <Suspense fallback=|| view! { <p>"Pending activity"</p> }>
            {move || Suspend::new(async move {
                let activity = activity.await;
                view! { <p>{activity}</p> }
            })}
        </Suspense>
    }
}

#[component]
fn ProjectPage() -> impl IntoView {
    let project = actions::use_project().blocking();
    view! {
        <Query resource=project let:name>
            {expect_context::<PageContext>().set_title(name.clone())}
            <h1>{name}</h1>
        </Query>
        <Activity />
    }
}

#[component]
fn MembersPage() -> impl IntoView {
    let members = actions::use_members().blocking();
    view! { <Query resource=members let:name><h1>{name}</h1></Query> }
}

#[component]
fn TheirsPage() -> impl IntoView {
    let theirs = actions::use_theirs().blocking();
    view! { <Query resource=theirs let:name><h1>{name}</h1></Query> }
}

#[component]
fn BrokenPage() -> impl IntoView {
    let broken = actions::use_broken().blocking();
    view! { <Query resource=broken let:name><h1>{name}</h1></Query> }
}

fn gate_page(refused: Refused) -> impl IntoView {
    view! { <h1>{format!("Gate {}", refused.status())}</h1> }
}

fn document(page: &PageContext, body: &str) -> String {
    let title = page.head().title.unwrap_or_default();
    format!("<!doctype html><html><head><title>{title}</title></head><body>{body}</body></html>")
}

fn router() -> Router<()> {
    let page = |path: &str| PageRoute::new(path, PolicyChain::root()).expect("page policy");
    // A versioned asset, so the router's build has a name of its own.
    let stylesheet = StaticAsset::new(Path::new("app.css"), b"main{}".to_vec());
    register_actions(Router::new().static_asset("/_f/app.css", stylesheet))
        .expect("actions register")
        .route(page("/project").view(ProjectPage, document))
        .expect("page route registers")
        .route(page("/members").view(MembersPage, document))
        .expect("page route registers")
        .route(page("/theirs").view(TheirsPage, document))
        .expect("page route registers")
        .route(page("/broken").view(BrokenPage, document))
        .expect("page route registers")
        .not_found(Route::html(
            "__not_found",
            |ctx: HttpContext<()>| async move {
                let rendered = render_page(&ctx, || view! { <h1>"Not found"</h1> });
                Ok(document(rendered.context(), rendered.body()))
            },
        ))
        .error_page(Route::html("__error", |ctx: HttpContext<()>| async move {
            let status = ctx.shown_error().map_or(0, |shown| shown.status());
            let rendered =
                render_page(&ctx, move || view! { <h1>{format!("Error {status}")}</h1> });
            Ok(document(rendered.context(), rendered.body()))
        }))
        .gate_page(PageRoute::gate(gate_page, document))
}

/// A page request as a browser sends it, carrying the navigation request header with the value
/// `navigate` when that is `Some`.
async fn request(path: &str, navigate: Option<&str>) -> ServerResponse {
    let mut headers = vec![
        ("sec-fetch-mode".to_owned(), "navigate".to_owned()),
        ("accept".to_owned(), "text/html".to_owned()),
    ];
    if let Some(value) = navigate {
        headers.push((NAVIGATE_HEADER.to_owned(), value.to_owned()));
    }
    let request =
        ServerRequest::new(Method::Get, path, ()).with_headers(headers.into_iter().collect());
    router().dispatch(request).await.buffered().await
}

fn html(response: &ServerResponse) -> String {
    std::str::from_utf8(response.body())
        .expect("HTML is UTF-8")
        .to_owned()
}

fn header<'a>(response: &'a ServerResponse, name: &str) -> Option<&'a str> {
    response
        .headers()
        .iter()
        .find(|(header, _)| header.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// The response headers, the navigation render's own (its name and the build's) left out and
/// the nonce, drawn afresh for every response, blanked: the content security policy is built
/// from it when the response leaves the server.
fn headers_but_the_navigation_render(response: &ServerResponse) -> Vec<(String, String)> {
    let mut headers: Vec<_> = response
        .headers()
        .iter()
        .filter(|(name, _)| {
            !name.eq_ignore_ascii_case(NAVIGATION_RENDER_HEADER)
                && !name.eq_ignore_ascii_case(BUILD_HEADER)
        })
        .map(|(name, value)| {
            let value = if name.eq_ignore_ascii_case(INTERNAL_CSP_NONCE_HEADER) {
                String::new()
            } else {
                value.clone()
            };
            (name.to_ascii_lowercase(), value)
        })
        .collect();
    headers.sort();
    headers
}

/// The document's head, up to its body.
fn head(html: &str) -> &str {
    html.split_once("<body>").map_or(html, |(head, _)| head)
}

/// The document's body: what the page render put together. The head is a page load's.
fn body(html: &str) -> &str {
    html.split_once("<body>").map_or(html, |(_, body)| body)
}

#[tokio::test]
async fn a_navigation_render_resolves_every_resource_in_place() {
    let response = request("/project", Some("1")).await;
    let html = html(&response);

    assert_eq!(response.status(), 200, "{html}");
    assert!(html.contains("<h1>Held project</h1>"), "{html}");
    assert!(html.contains("<p>Recent activity</p>"), "{html}");
    assert!(!html.contains("Pending activity"), "no fallback: {html}");
    assert!(!html.contains("<template"), "no out-of-order chunk: {html}");
    assert!(html.ends_with("</body></html>"), "a whole document: {html}");
}

#[tokio::test]
async fn a_navigation_render_carries_no_script_and_no_serialised_data() {
    let html = html(&request("/project", Some("1")).await);

    assert!(!body(&html).contains("<script"), "{html}");
    assert!(!html.contains("__RESOLVED_RESOURCES"), "{html}");
    assert!(!html.contains("__SERIALIZED_ERRORS"), "{html}");
}

#[tokio::test]
async fn a_navigation_render_names_itself_and_a_page_load_does_not() {
    let navigation = request("/project", Some("1")).await;
    let load = request("/project", None).await;

    assert_eq!(
        header(&navigation, NAVIGATION_RENDER_HEADER),
        Some(NAVIGATION_RENDER)
    );
    assert_eq!(header(&load, NAVIGATION_RENDER_HEADER), None);
}

#[tokio::test]
async fn a_navigation_render_names_the_build_its_head_names() {
    let name = BuildName::of(&router().asset_addresses());
    assert_ne!(
        name,
        BuildName::UNVERSIONED,
        "the router versions its assets"
    );
    let navigation = request("/project", Some("1")).await;
    let load = request("/project", None).await;

    assert_eq!(header(&navigation, BUILD_HEADER), Some(name.as_str()));
    let meta = format!("<meta name=\"{BUILD_META}\" content=\"{name}\">");
    for response in [&navigation, &load] {
        let html = html(response);
        assert_eq!(head(&html).matches(&meta).count(), 1, "{html}");
        assert_eq!(html.matches(BUILD_META).count(), 1, "once: {html}");
    }
}

#[tokio::test]
async fn a_page_load_still_streams_out_of_order_with_its_serialised_data() {
    let html = html(&request("/project", None).await);

    let fallback = html.find("Pending activity").expect("the fallback is sent");
    let resolved = html.find("Recent activity").expect("the resource arrives");
    assert!(fallback < resolved, "{html}");
    assert!(html.contains("<template"), "{html}");
    assert!(html.contains("__RESOLVED_RESOURCES=["), "{html}");
    assert!(html.contains("<script nonce=\""), "{html}");
}

#[tokio::test]
async fn the_status_is_that_of_a_page_load() {
    let navigation = request("/project", Some("1")).await;
    let load = request("/project", None).await;

    assert_eq!(navigation.status(), load.status());
}

#[tokio::test]
async fn the_head_is_that_of_a_page_load() {
    let navigation = html(&request("/project", Some("1")).await);
    let load = html(&request("/project", None).await);

    assert_eq!(head(&navigation), head(&load));
    assert!(head(&navigation).contains("<title>Held project</title>"));
}

#[tokio::test]
async fn the_headers_are_those_of_a_page_load() {
    let navigation = request("/project", Some("1")).await;
    let load = request("/project", None).await;

    assert_eq!(
        headers_but_the_navigation_render(&navigation),
        headers_but_the_navigation_render(&load)
    );
}

#[tokio::test]
async fn any_value_of_the_header_is_a_navigation_render() {
    let long = "x".repeat(4096);
    for value in ["", "0", "é世界", long.as_str(), "<script>alert(1)</script>"] {
        let response = request("/project", Some(value)).await;
        let html = html(&response);
        assert_eq!(response.status(), 200, "{value:?}: {html}");
        assert_eq!(
            header(&response, NAVIGATION_RENDER_HEADER),
            Some(NAVIGATION_RENDER),
            "{value:?}"
        );
        assert!(html.contains("<p>Recent activity</p>"), "{value:?}: {html}");
        assert!(!body(&html).contains("<script"), "{value:?}: {html}");
    }
}

#[tokio::test]
async fn a_blocking_query_asking_for_sign_in_answers_the_gate_on_a_navigation() {
    for navigate in [None, Some("1")] {
        let response = request("/members", navigate).await;
        let html = html(&response);
        assert_eq!(response.status(), 401, "{navigate:?}: {html}");
        assert!(html.contains("<h1>Gate 401</h1>"), "{navigate:?}: {html}");
    }
}

#[tokio::test]
async fn a_blocking_query_refused_answers_the_not_found_page_on_a_navigation() {
    for navigate in [None, Some("1")] {
        let response = request("/theirs", navigate).await;
        let html = html(&response);
        assert_eq!(response.status(), 404, "{navigate:?}: {html}");
        assert!(html.contains("<h1>Not found</h1>"), "{navigate:?}: {html}");
    }
}

#[tokio::test]
async fn a_blocking_query_that_fails_answers_the_error_page_on_a_navigation() {
    for navigate in [None, Some("1")] {
        let response = request("/broken", navigate).await;
        let html = html(&response);
        assert_eq!(response.status(), 500, "{navigate:?}: {html}");
        assert!(html.contains("<h1>Error 500</h1>"), "{navigate:?}: {html}");
    }
}
