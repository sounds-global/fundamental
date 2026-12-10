//! A form post the navigator sends with `fetch` is answered as the browser's own form post.

use fundamental_api::{
    AnyError, ApiListener, ApiServer, HttpContext, Redirect, Route, Router, ServerConfig,
    ServerListener, ServerResult,
};
use fundamental_auth::{AuthError, AuthenticatedPrincipal, InvalidToken, PrincipalVerifier};
use fundamental_core::UserId;
use fundamental_core::secrets::SecretString;
use fundamental_macros::{Error, action};
use fundamental_server::{CredentialSource, LoginRoute, NAVIGATE_HEADER, PageAuth, PublicRoute};
use reqwest::{Client, redirect::Policy};
use serde::{Deserialize, Serialize};

// Referenced only inside the handlers' signatures, which the macro relocates.
type _Ctx = HttpContext<AppState>;

const SESSION_COOKIE: &str = "__Host-session";

#[derive(Clone)]
struct AppState;

#[derive(Serialize, Deserialize)]
struct Note {
    text: String,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    saved: bool,
}

#[derive(Debug, Error)]
enum NoteError {
    #[error(code = "TEST_422", message = "A note needs text", status = 422)]
    Empty,
}

/// Saves a note: a form is sent on to the saved note, an empty note is refused.
fn save_note(ctx: &HttpContext<AppState>, note: &Note) -> Result<Saved, AnyError> {
    if note.text.is_empty() {
        return Err(AnyError::new(NoteError::Empty));
    }
    if ctx.is_form_submission() {
        ctx.redirect(Redirect::see_other("/notes/saved")?);
    }
    Ok(Saved { saved: true })
}

#[action(POST, "/notes", accepts_form)]
async fn notes(ctx: HttpContext<AppState>, input: Note) -> Result<Saved, AnyError> {
    save_note(&ctx, &input)
}

#[action(POST, "/private/notes", accepts_form)]
async fn private_notes(ctx: HttpContext<AppState>, input: Note) -> Result<Saved, AnyError> {
    save_note(&ctx, &input)
}

/// Accepts the one session `alice`.
struct Sessions;

impl PrincipalVerifier for Sessions {
    async fn verify(&self, token: &SecretString) -> Result<AuthenticatedPrincipal, AuthError> {
        match token.expose().as_str() {
            "alice" => Ok(AuthenticatedPrincipal {
                user_id: UserId::new("alice"),
                device_id: None,
                scopes: Vec::new(),
                expires_at: i64::MAX,
            }),
            _ => Err(AuthError::Invalid(InvalidToken::Unrecognised)),
        }
    }
}

async fn error_page(context: HttpContext<AppState>) -> Result<String, AnyError> {
    let shown = context.shown_error();
    Ok(format!(
        "<h1>{}</h1>",
        shown.map_or("nothing".to_owned(), |shown| format!(
            "{} {}",
            shown.code(),
            shown.status()
        ))
    ))
}

fn router() -> ServerResult<Router<AppState>> {
    Ok(Router::new()
        .route(notes_route())?
        .route(private_notes_route())?
        .error_page(Route::html("__error", error_page))
        .middleware(PageAuth::new(
            LoginRoute::new("/login"),
            &PublicRoute::exactly(["/notes"]),
        )))
}

async fn serve() -> ApiListener {
    let address = "127.0.0.1:0".parse().expect("a loopback address parses");
    ApiServer::new(
        ServerConfig::new(address)
            .with_credential_source(CredentialSource::cookie(SESSION_COOKIE))
            .with_trusted_write_origins(Vec::new()),
        AppState,
        router().expect("the routes are unique"),
    )
    .with_verifier(Sessions)
    .serve()
    .await
    .expect("binds an ephemeral port")
}

/// Who sent a form post.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sender {
    /// The browser's own form navigation.
    Browser,
    /// The navigator's `fetch`, with the navigation request header.
    Navigator,
    /// A script's `fetch`, without the navigation request header.
    Script,
}

/// Where a post comes from, as the browser says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Site {
    Same,
    Cross,
    /// No fetch metadata at all, and an `Origin` naming another site.
    ForgedOrigin,
}

#[derive(Debug, PartialEq, Eq)]
struct Answer {
    status: u16,
    location: Option<String>,
    content_type: Option<String>,
    body: String,
}

/// One post of `text` to `path`, as `sender` sends it from `site`, with the session `session`.
struct Post<'a> {
    path: &'a str,
    text: &'a str,
    sender: Sender,
    site: Site,
    session: Option<&'a str>,
}

impl Post<'_> {
    async fn send(&self, listener: &ApiListener) -> Answer {
        let client = Client::builder()
            .redirect(Policy::none())
            .build()
            .expect("a client builds from defaults");
        let mut request = client
            .post(format!("http://{}{}", listener.local_addr(), self.path))
            .header("accept", "text/html,application/xhtml+xml,*/*;q=0.8")
            .form(&[("text", self.text)]);
        let (mode, dest) = match self.sender {
            Sender::Browser => ("navigate", "document"),
            Sender::Navigator | Sender::Script => ("cors", "empty"),
        };
        let (fetch_site, origin) = match self.site {
            Site::Same => (Some("same-origin"), None),
            Site::Cross => (Some("cross-site"), Some("https://evil.example")),
            Site::ForgedOrigin => (None, Some("https://evil.example")),
        };
        if let Some(fetch_site) = fetch_site {
            request = request
                .header("sec-fetch-mode", mode)
                .header("sec-fetch-dest", dest)
                .header("sec-fetch-site", fetch_site);
        }
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        if self.sender == Sender::Navigator {
            request = request.header(NAVIGATE_HEADER, "1");
        }
        if let Some(session) = self.session {
            request = request.header("cookie", format!("{SESSION_COOKIE}={session}"));
        }
        let response = request.send().await.expect("the server answers");
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
        };
        Answer {
            status: response.status().as_u16(),
            location: header("location"),
            content_type: header("content-type"),
            body: response.text().await.expect("a body"),
        }
    }
}

/// A same-origin post of `text` to `path` by `sender`, without a session.
fn post<'a>(path: &'a str, text: &'a str, sender: Sender) -> Post<'a> {
    Post {
        path,
        text,
        sender,
        site: Site::Same,
        session: None,
    }
}

#[tokio::test]
async fn a_navigator_post_is_redirected_where_a_browser_form_post_is() {
    let listener = serve().await;
    for session in [None, Some("alice")] {
        let browser = Post {
            session,
            ..post("/notes", "milk", Sender::Browser)
        }
        .send(&listener)
        .await;
        let navigator = Post {
            session,
            ..post("/notes", "milk", Sender::Navigator)
        }
        .send(&listener)
        .await;
        assert_eq!(browser.status, 303, "{browser:?}");
        assert_eq!(browser.location.as_deref(), Some("/notes/saved"));
        assert_eq!(navigator.status, browser.status, "{navigator:?}");
        assert_eq!(navigator.location, browser.location);
    }
    listener.stop().await.expect("stops cleanly");
}

#[tokio::test]
async fn a_refused_input_is_answered_alike_to_both_senders() {
    let listener = serve().await;
    let browser = post("/notes", "", Sender::Browser).send(&listener).await;
    let navigator = post("/notes", "", Sender::Navigator).send(&listener).await;

    assert_eq!(browser.status, 422, "{browser:?}");
    assert_eq!(browser.body, "<h1>TEST_422 422</h1>");
    assert_eq!(navigator.status, browser.status, "{navigator:?}");
    assert_eq!(navigator.content_type, browser.content_type);
    assert_eq!(navigator.body, browser.body);
    listener.stop().await.expect("stops cleanly");
}

#[tokio::test]
async fn a_navigator_post_without_a_session_goes_where_a_browser_form_post_goes() {
    let listener = serve().await;
    let browser = post("/private/notes", "milk", Sender::Browser)
        .send(&listener)
        .await;
    let navigator = post("/private/notes", "milk", Sender::Navigator)
        .send(&listener)
        .await;

    assert_eq!(browser.status, 303, "{browser:?}");
    assert!(
        browser
            .location
            .as_deref()
            .is_some_and(|location| location.starts_with("/login")),
        "{browser:?}"
    );
    assert_eq!(navigator.status, browser.status, "{navigator:?}");
    assert_eq!(navigator.location, browser.location);
    listener.stop().await.expect("stops cleanly");
}

#[tokio::test]
async fn a_script_post_without_the_header_is_answered_as_a_program() {
    let listener = serve().await;
    let refused = post("/notes", "", Sender::Script).send(&listener).await;
    assert_eq!(refused.status, 422);
    assert!(
        refused
            .content_type
            .as_deref()
            .is_some_and(|value| value.starts_with("application/json")),
        "{refused:?}"
    );
    assert!(refused.body.contains("TEST_422"), "{refused:?}");

    let signed_out = post("/private/notes", "milk", Sender::Script)
        .send(&listener)
        .await;
    assert_eq!(signed_out.status, 401, "{signed_out:?}");
    assert_eq!(signed_out.location, None);
    listener.stop().await.expect("stops cleanly");
}

#[tokio::test]
async fn the_cross_site_write_guard_refuses_with_and_without_the_header() {
    let listener = serve().await;
    for site in [Site::Cross, Site::ForgedOrigin] {
        for session in [None, Some("alice")] {
            let without = Post {
                site,
                session,
                ..post("/notes", "milk", Sender::Script)
            }
            .send(&listener)
            .await;
            let with = Post {
                site,
                session,
                ..post("/notes", "milk", Sender::Navigator)
            }
            .send(&listener)
            .await;
            assert_eq!(without.status, 403, "{site:?}: {without:?}");
            assert!(without.body.contains("API_015"), "{site:?}: {without:?}");
            assert_eq!(
                with, without,
                "{site:?}: the header is not honoured on a request from another site"
            );
        }
    }
    listener.stop().await.expect("stops cleanly");
}
