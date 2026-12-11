use fundamental_api::ApiServer;
use fundamental_auth::PrincipalVerifier;
use fundamental_core::AnyError;
use fundamental_server::{Router, SecurityHeaders, ServerConfig};
use tracing::error;

use crate::{WebListener, hydration_script_csp_hash};

/// A server-rendered web surface: a [`Router<S>`] of page routes served over HTTP.
pub struct WebServer<S> {
    inner: ApiServer<S>,
}

impl<S> WebServer<S>
where
    S: Clone + Send + Sync + 'static,
{
    /// Creates a web server that serves `router` over `state`; no headers set means [`SecurityHeaders::web`].
    pub fn new(config: ServerConfig, state: S, router: Router<S>) -> Self {
        let config = match config.security_headers() {
            Some(_) => config,
            None => config.with_security_headers(Self::default_headers()),
        };
        Self {
            inner: ApiServer::new(config, state, router),
        }
    }

    /// The web default, admitting the hydration script by its hash; strict without it if malformed.
    fn default_headers() -> SecurityHeaders {
        match hydration_script_csp_hash() {
            Ok(hash) => SecurityHeaders::web().with_script_hash(hash),
            Err(problem) => {
                error!(
                    error_code = "API_018",
                    %problem,
                    "the hydration script's hash is malformed; islands will not hydrate"
                );
                SecurityHeaders::web()
            }
        }
    }

    /// Resolves the caller's credential into a principal with `verifier`.
    #[must_use]
    pub fn with_verifier<V>(self, verifier: V) -> Self
    where
        V: PrincipalVerifier + Send + Sync + 'static,
    {
        Self {
            inner: self.inner.with_verifier(verifier),
        }
    }

    /// Binds the configured address and begins serving, returning the running listener.
    ///
    /// # Errors
    /// Returns an [`AnyError`] wrapping
    /// [`ServerError::MissingVerifier`](fundamental_server::ServerError::MissingVerifier)
    /// if principal-gated routes are mounted with no
    /// [`with_verifier`](Self::with_verifier),
    /// [`ServerError::CredentialSourceWithoutVerifier`](fundamental_server::ServerError::CredentialSourceWithoutVerifier)
    /// if a cookie credential source is configured with no verifier, or
    /// [`ServerError::Bind`](fundamental_server::ServerError::Bind) if the
    /// configured address cannot be bound.
    pub async fn serve(self) -> Result<WebListener, AnyError> {
        self.inner.serve().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fundamental_auth::{AuthError, AuthenticatedPrincipal, InvalidToken, UserId};
    use fundamental_core::secrets::SecretString;
    use fundamental_server::{CredentialSource, HttpContext, Route, ServerListener, auth};
    use leptos::prelude::*;
    use reqwest::{Client, Response, get};
    use serde_json::Value;

    use crate::{Document, default_document, render_page, render_to_html};

    #[derive(Clone)]
    struct State {
        title: &'static str,
    }

    fn router() -> Router<State> {
        Router::new()
            .route(Route::html("/", |ctx: HttpContext<State>| async move {
                let title = ctx.state().title;
                Ok(render_to_html(move || {
                    view! { <main><h1>{title}</h1></main> }
                }))
            }))
            .expect("unique route")
    }

    /// Serves `router` over the test [`State`] on an ephemeral loopback port.
    ///
    /// With a `verifier`, the server also reads the [`SESSION`] cookie as its credential.
    async fn start(router: Router<State>, verifier: Option<StubVerifier>) -> WebListener {
        let config = ServerConfig::new("127.0.0.1:0".parse().expect("addr"));
        let state = State { title: "Home" };
        let server = match verifier {
            Some(verifier) => WebServer::new(
                config.with_credential_source(CredentialSource::cookie(SESSION)),
                state,
                router,
            )
            .with_verifier(verifier),
            None => WebServer::new(config, state, router),
        };
        server.serve().await.expect("binds an ephemeral port")
    }

    /// The value of the `name` header, if it is present and visible ASCII.
    fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    }

    #[tokio::test]
    async fn serves_a_server_rendered_page() {
        let listener = start(router(), None).await;
        let url = format!("http://{}/", listener.local_addr());

        let response = Client::new().get(&url).send().await.expect("request sent");
        assert_eq!(response.status(), 200);
        assert_eq!(
            header(&response, "content-type"),
            Some("text/html; charset=utf-8"),
        );
        let body = response.text().await.expect("text body");
        assert!(body.contains("<h1>"), "body: {body}");
        assert!(body.contains("Home"), "body: {body}");

        listener.stop().await.expect("stops cleanly");
    }

    #[tokio::test]
    async fn a_default_web_server_is_strict() {
        let listener = start(router(), None).await;
        let response = Client::new()
            .get(format!("http://{}/", listener.local_addr()))
            .send()
            .await
            .expect("request sent");
        let hash = hydration_script_csp_hash().expect("well formed").source();
        let csp = header(&response, "content-security-policy").expect("a csp");
        assert!(
            csp.contains(&format!("script-src 'self' 'wasm-unsafe-eval' {hash}")),
            "{csp}"
        );
        assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
        assert_eq!(header(&response, "x-frame-options"), Some("DENY"));
        assert_eq!(header(&response, "x-content-type-options"), Some("nosniff"));
        assert_eq!(
            header(&response, "cross-origin-opener-policy"),
            Some("same-origin")
        );
        assert_eq!(
            header(&response, "strict-transport-security"),
            None,
            "HSTS is configured, not assumed"
        );
        listener.stop().await.expect("stops cleanly");
    }

    fn document_router(document: Document) -> Router<State> {
        let router = Router::new()
            .route(Route::html("/", |ctx: HttpContext<State>| async move {
                Ok(render_page(&ctx, || view! { <main>"home"</main> })
                    .into_document(default_document))
            }))
            .expect("unique route");
        document.install(router).expect("installs")
    }

    async fn page_and_script(router: Router<State>) -> (String, Response, WebListener) {
        let listener = start(router, None).await;
        let base = format!("http://{}", listener.local_addr());
        let html = get(format!("{base}/"))
            .await
            .expect("page")
            .text()
            .await
            .expect("text body");
        let marker = "<script type=\"module\" src=\"";
        assert_eq!(html.matches(marker).count(), 1, "{html}");
        let start = html.find(marker).expect("the tag") + marker.len();
        let src = &html[start..start + html[start..].find('"').expect("closed")];
        assert!(src.starts_with("/_fundamental/navigator.js"), "{src}");
        let script = get(format!("{base}{src}")).await.expect("script");
        (html, script, listener)
    }

    #[tokio::test]
    async fn a_page_without_an_island_bundle_loads_the_navigator() {
        let (html, script, listener) = page_and_script(document_router(Document::new())).await;
        assert!(html.find("<script").expect("a script") < html.find("</head>").expect("a head"));
        assert_eq!(script.status(), 200);
        assert_eq!(
            header(&script, "content-type"),
            Some("text/javascript; charset=utf-8"),
        );
        assert_eq!(
            header(&script, "x-content-type-options"),
            Some("nosniff"),
            "the script is not sniffable"
        );
        listener.stop().await.expect("stops cleanly");
    }

    #[tokio::test]
    async fn a_page_with_an_island_bundle_loads_the_navigator_once_and_keeps_its_policy() {
        let (html, script, listener) = page_and_script(document_router(
            Document::new().bundle("/_fundamental/app.js"),
        ))
        .await;
        assert!(
            html.contains("data-wasm=\"/_fundamental/app_bg.wasm\""),
            "{html}"
        );
        let csp = header(&script, "content-security-policy").expect("a csp");
        let hash = hydration_script_csp_hash().expect("well formed").source();
        assert!(
            csp.contains(&format!("script-src 'self' 'wasm-unsafe-eval' {hash}")),
            "the policy is the strict default, unchanged by the navigator: {csp}"
        );
        listener.stop().await.expect("stops cleanly");
    }

    #[tokio::test]
    async fn the_navigator_is_served_without_a_session_to_get_and_head_only() {
        let (_, _, listener) = page_and_script(document_router(Document::new())).await;
        let url = format!("http://{}/_fundamental/navigator.js", listener.local_addr());
        let client = Client::new();
        assert_eq!(client.head(&url).send().await.expect("head").status(), 200);
        let write = client
            .post(&url)
            .header("origin", format!("http://{}", listener.local_addr()))
            .send()
            .await
            .expect("post");
        assert_ne!(write.status(), 200);
        listener.stop().await.expect("stops cleanly");
    }

    #[tokio::test]
    async fn the_served_navigator_reads_the_headers_and_slot_comments_the_server_writes() {
        let (_, script, listener) = page_and_script(document_router(Document::new())).await;
        let script = script.text().await.expect("the script's text");
        for literal in [
            fundamental_server::NAVIGATE_HEADER,
            crate::NAVIGATION_RENDER_HEADER,
            crate::slot::SLOT_OPENING,
            crate::slot::SLOT_CLOSING,
        ] {
            assert!(
                script.contains(&format!("\"{literal}\"")),
                "the navigator has no string literal {literal:?}"
            );
        }
        listener.stop().await.expect("stops cleanly");
    }

    const SESSION: &str = "__Host-session";

    struct StubVerifier;

    impl PrincipalVerifier for StubVerifier {
        async fn verify(&self, token: &SecretString) -> Result<AuthenticatedPrincipal, AuthError> {
            if token.expose() == "good-token" {
                Ok(AuthenticatedPrincipal {
                    user_id: UserId::new("staff-1"),
                    device_id: None,
                    scopes: Vec::new(),
                    expires_at: 0,
                })
            } else {
                Err(AuthError::Invalid(InvalidToken::Unrecognised))
            }
        }
    }

    fn signed_in_router() -> Router<State> {
        router()
            .route(
                Route::post("/save", |ctx: HttpContext<State>, _: ()| async move {
                    let principal = ctx.principal()?;
                    Ok(format!("saved for {}", principal.user_id))
                })
                .middleware(auth),
            )
            .expect("unique route")
    }

    async fn start_signed_in() -> WebListener {
        start(signed_in_router(), Some(StubVerifier)).await
    }

    #[tokio::test]
    async fn a_web_surface_can_serve_an_auth_gated_route() {
        let listener = start_signed_in().await;
        assert!(
            listener
                .local_addr()
                .address()
                .expect("a bound address")
                .port()
                > 0
        );
        listener.stop().await.expect("stops cleanly");
    }

    #[tokio::test]
    async fn a_session_cookie_authenticates_a_write() {
        let listener = start_signed_in().await;
        let addr = listener.local_addr();

        let response = Client::new()
            .post(format!("http://{addr}/save"))
            .header("cookie", format!("{SESSION}=good-token"))
            .header("origin", format!("http://{addr}"))
            .send()
            .await
            .expect("request sent");
        assert_eq!(response.status(), 200);
        assert!(
            response
                .text()
                .await
                .expect("text body")
                .contains("staff-1"),
            "the page's own action ran with the principal the cookie resolved to"
        );

        listener.stop().await.expect("stops cleanly");
    }

    // A cross-site `<form>` needs no preflight, and a body is decoded without consulting `Content-Type`.
    #[tokio::test]
    async fn a_cross_site_form_post_cannot_use_the_session() {
        let listener = start_signed_in().await;
        let addr = listener.local_addr();

        let response = Client::new()
            .post(format!("http://{addr}/save"))
            .header("cookie", format!("{SESSION}=good-token"))
            .header("origin", "https://evil.test")
            .header("content-type", "application/x-www-form-urlencoded")
            .body("")
            .send()
            .await
            .expect("request sent");
        assert_eq!(response.status(), 403);
        let value: Value = response.json().await.expect("json body");
        assert_eq!(value["error"], "API_015");

        listener.stop().await.expect("stops cleanly");
    }

    #[tokio::test]
    async fn a_page_is_still_served_to_a_signed_out_visitor() {
        let listener = start_signed_in().await;
        let response = Client::new()
            .get(format!("http://{}/", listener.local_addr()))
            .send()
            .await
            .expect("request sent");
        assert_eq!(
            response.status(),
            200,
            "a public page must not require the session an action does"
        );

        listener.stop().await.expect("stops cleanly");
    }
}
