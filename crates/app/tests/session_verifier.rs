//! An app whose web listener reads a session cookie, its session verifier attached through the
//! builder or a part, served on loopback.

use std::fs::write;
use std::time::Duration;

use fundamental_app::{App, AppPart, Served};
use fundamental_auth::{
    AuthError, AuthenticatedPrincipal, InvalidToken, PrincipalVerifier, SharedVerifier, UserId,
};
use fundamental_config::AppSettings;
use fundamental_core::secrets::SecretString;
use fundamental_core::{AnyError, Environment};
use fundamental_server::{
    CredentialSource, HttpContext, Route, Router, ServerConfig, ServerError, auth,
};
use reqwest::{Client, StatusCode};
use tempfile::tempdir;
use tokio::spawn;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tracing::debug;
use tracing_test::traced_test;

use support::{cause_codes, free_port};

mod support;

/// The cookie the test app's web listener reads its session from.
const SESSION: &str = "__Host-session";

/// The one session the test verifier knows.
const GOOD: &str = "good-session";

/// The test app's state: the reader's greeting.
#[derive(Clone)]
struct Site {
    greeting: &'static str,
}

/// Knows one session, [`GOOD`], as the reader `reader-1`.
struct OneSession;

impl PrincipalVerifier for OneSession {
    async fn verify(&self, token: &SecretString) -> Result<AuthenticatedPrincipal, AuthError> {
        if token.expose() == GOOD {
            Ok(AuthenticatedPrincipal {
                user_id: UserId::new("reader-1"),
                device_id: None,
                scopes: Vec::new(),
                expires_at: 0,
            })
        } else {
            Err(AuthError::Invalid(InvalidToken::Unrecognised))
        }
    }
}

/// A public front page, greeting every reader.
fn register_front_page(router: Router<Site>) -> Result<Router<Site>, ServerError> {
    router.route(Route::html("/", |ctx: HttpContext<Site>| async move {
        Ok(format!("<h1>{}</h1>", ctx.state().greeting))
    }))
}

/// A public front page and an account page only a signed-in reader is served.
fn register_pages(router: Router<Site>) -> Result<Router<Site>, ServerError> {
    register_front_page(router)?.route(
        Route::html("/account", |ctx: HttpContext<Site>| async move {
            let principal = ctx.principal()?;
            Ok(format!("<h1>account of {}</h1>", principal.user_id))
        })
        .middleware(auth),
    )
}

/// Reads the web listener's credential from the [`SESSION`] cookie.
struct CookieSessions;

impl AppPart<Site> for CookieSessions {
    fn install(
        &self,
        _served: &Served,
        router: Router<Site>,
        server: ServerConfig,
    ) -> Result<(Router<Site>, ServerConfig), AnyError> {
        Ok((
            router,
            server.with_credential_source(CredentialSource::cookie(SESSION)),
        ))
    }
}

/// Reads sessions from the [`SESSION`] cookie, as [`CookieSessions`] does, and verifies them
/// with [`OneSession`].
struct SignedInSessions;

impl AppPart<Site> for SignedInSessions {
    fn install(
        &self,
        served: &Served,
        router: Router<Site>,
        server: ServerConfig,
    ) -> Result<(Router<Site>, ServerConfig), AnyError> {
        CookieSessions.install(served, router, server)
    }

    fn verifier(
        &self,
        _served: &Served,
        _state: &Site,
    ) -> Result<Option<SharedVerifier>, AnyError> {
        Ok(Some(SharedVerifier::new(OneSession)))
    }
}

/// Reads sessions from the [`SESSION`] cookie, as [`CookieSessions`] does, but cannot build
/// its verifier.
struct BrokenSessions;

impl AppPart<Site> for BrokenSessions {
    fn install(
        &self,
        served: &Served,
        router: Router<Site>,
        server: ServerConfig,
    ) -> Result<(Router<Site>, ServerConfig), AnyError> {
        CookieSessions.install(served, router, server)
    }

    fn verifier(
        &self,
        _served: &Served,
        _state: &Site,
    ) -> Result<Option<SharedVerifier>, AnyError> {
        Err(stand_in_cause())
    }
}

/// A cause a verifier cannot be built for, `API_013`, standing in for a real one.
fn stand_in_cause() -> AnyError {
    AnyError::new(ServerError::MissingVerifier {
        routes: "a stand-in cause".to_owned(),
    })
}

/// The test app, its pages served over a [`Site`].
fn site() -> App<Site> {
    App::new("www").pages(register_pages).state(|_| {
        Ok(Site {
            greeting: "welcome",
        })
    })
}

/// The app `www`, its web listener on `port`, from a manifest in a directory dropped once loaded.
fn settings(port: u16) -> AppSettings {
    let dir = tempdir().expect("a directory");
    let manifest = dir.path().join(AppSettings::MANIFEST);
    write(
        &manifest,
        format!(
            "[server]\ntls = \"terminated_upstream\"\n[apps.www]\nweb = {{ host = \"127.0.0.1\", port = {port} }}\n"
        ),
    )
    .expect("written");
    AppSettings::load_in("www", &manifest, Environment::Development).expect("the manifest loads")
}

/// `app` serving on `port` until the returned sender is sent to or dropped.
fn serve(app: App<Site>, port: u16) -> (oneshot::Sender<()>, JoinHandle<Result<(), AnyError>>) {
    let (stop, stopped) = oneshot::channel::<()>();
    let served = spawn(async move {
        app.serve_until(&settings(port), async move {
            if stopped.await.is_err() {
                debug!("the stop sender was dropped, so the app stops");
            }
        })
        .await
    });
    (stop, served)
}

/// A page's status and body.
type Answer = (StatusCode, String);

/// The answers to `path` with each of `sessions` (the session cookie's value, or no cookie
/// when `None`) from the app `make` builds, served on a
/// free port and stopped cleanly once it answered.
///
/// A port is picked free and released before the app binds it, so another test may take it in
/// between; the app then fails to bind (`API_010`), and the whole serve is tried again.
async fn ask(make: impl Fn() -> App<Site>, path: &str, sessions: &[Option<&str>]) -> Vec<Answer> {
    for _ in 0..5 {
        let port = free_port();
        let (stop, mut served) = serve(make(), port);
        let answers = tokio::select! {
            answers = answer(port, path, sessions) => answers,
            outcome = &mut served => match outcome.expect("the app's task ends") {
                Err(error) if cause_codes(&error).contains(&"API_010") => continue,
                outcome => panic!("the app stopped before it was told to: {outcome:?}"),
            },
        };
        let still_serving = stop.send(()).is_ok();
        match served.await.expect("the app's task ends") {
            Err(error) if cause_codes(&error).contains(&"API_010") => continue,
            outcome => outcome.unwrap_or_else(|error| panic!("{error:?}")),
        }
        assert!(still_serving, "the app stopped before it was told to");
        return answers;
    }
    panic!("no free port could be bound in five tries");
}

/// The answers to `path` on `port` with each of `sessions`, once a listener answers.
async fn answer(port: u16, path: &str, sessions: &[Option<&str>]) -> Vec<Answer> {
    let client = Client::new();
    let url = format!("http://127.0.0.1:{port}{path}");
    for _ in 0..100 {
        if client
            .get(format!("http://127.0.0.1:{port}/"))
            .send()
            .await
            .is_ok()
        {
            let mut answers = Vec::new();
            for session in sessions {
                answers.push(get(&client, &url, *session).await);
            }
            return answers;
        }
        sleep(Duration::from_millis(50)).await;
    }
    panic!("the web listener on {port} never answered");
}

/// The answer to a `GET` of `url`, with `session` as the session cookie's value, or no cookie
/// when `None`.
async fn get(client: &Client, url: &str, session: Option<&str>) -> Answer {
    let request = match session {
        Some(session) => client
            .get(url)
            .header("cookie", format!("{SESSION}={session}")),
        None => client.get(url),
    };
    let response = request.send().await.expect("request sent");
    let status = response.status();
    (status, response.text().await.expect("a body"))
}

/// Asserts that a signed-in reader is served the account page and a stranger is not.
fn assert_signed_in(answers: &[Answer]) {
    let [(signed_in, page), (anonymous, _), (forged, _)] = answers else {
        panic!("three answers, got {answers:?}");
    };
    assert_eq!(*signed_in, StatusCode::OK, "{page}");
    assert!(page.contains("account of reader-1"), "{page}");
    assert_eq!(*anonymous, StatusCode::UNAUTHORIZED);
    assert_eq!(*forged, StatusCode::UNAUTHORIZED);
}

const SESSIONS: [Option<&str>; 3] = [Some(GOOD), None, Some("forged")];

#[tokio::test]
#[traced_test]
async fn a_verifier_the_builder_attaches_signs_a_cookie_session_in() {
    let answers = ask(
        || {
            site()
                .part(CookieSessions)
                .verifier(|_: &Served, _: &Site| Ok::<_, AnyError>(OneSession))
        },
        "/account",
        &SESSIONS,
    )
    .await;

    assert_signed_in(&answers);
    assert!(logs_contain("the web listener verifies sessions"));
    assert!(logs_contain("given_by=the app"));
}

#[tokio::test]
#[traced_test]
async fn a_verifier_a_part_attaches_signs_a_cookie_session_in() {
    let answers = ask(|| site().part(SignedInSessions), "/account", &SESSIONS).await;

    assert_signed_in(&answers);
    assert!(logs_contain(
        "given_by=the part session_verifier::SignedInSessions"
    ));
}

#[tokio::test]
#[traced_test]
async fn a_cookie_session_with_no_verifier_is_refused_at_start_up() {
    let (_stop, served) = serve(site().part(CookieSessions), free_port());

    let error = served
        .await
        .expect("the app's task ends")
        .expect_err("a cookie session nothing verifies is refused");

    assert_eq!(error.get().error_code(), "SERVE_012", "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
    assert!(logs_contain("the app stopped"));
    assert!(logs_contain("SERVE_012"));
    assert!(logs_contain(SESSION), "the log names the cookie");
    assert!(
        !logs_contain("serving the app"),
        "the runtime, and so every listener, never started"
    );
}

#[test]
fn a_check_refuses_a_cookie_session_with_no_verifier() {
    let error = site()
        .part(CookieSessions)
        .check(&settings(free_port()))
        .expect_err("a cookie session nothing verifies is refused");
    assert_eq!(error.get().error_code(), "SERVE_012", "{error:?}");
}

#[test]
fn a_check_passes_a_cookie_session_with_a_verifier() {
    site()
        .part(SignedInSessions)
        .check(&settings(free_port()))
        .unwrap_or_else(|error| panic!("{error:?}"));
}

#[test]
fn two_verifiers_are_refused_by_a_check_naming_who_gave_each() {
    let error = site()
        .part(SignedInSessions)
        .verifier(|_: &Served, _: &Site| Ok::<_, AnyError>(OneSession))
        .check(&settings(free_port()))
        .expect_err("two verifiers leave which one verifies a session unclear");
    assert_eq!(error.get().error_code(), "SERVE_013", "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
    let message = error.to_string();
    assert!(
        message.contains("the app, the part session_verifier::SignedInSessions"),
        "{message}"
    );
}

#[tokio::test]
#[traced_test]
async fn two_verifiers_are_refused_at_start_up_and_logged_with_who_gave_each() {
    let app = site()
        .part(SignedInSessions)
        .verifier(|_: &Served, _: &Site| Ok::<_, AnyError>(OneSession));
    let (_stop, served) = serve(app, free_port());

    let error = served
        .await
        .expect("the app's task ends")
        .expect_err("two verifiers are refused");

    assert_eq!(error.get().error_code(), "SERVE_013", "{error:?}");
    assert!(logs_contain("the app stopped"));
    assert!(logs_contain("SERVE_013"));
    assert!(logs_contain(
        "the app, the part session_verifier::SignedInSessions"
    ));
    assert!(!logs_contain("serving the app"), "no listener opened");
}

#[test]
fn a_verifier_the_builder_cannot_build_refuses_the_start_naming_the_app() {
    let error = site()
        .part(CookieSessions)
        .verifier(|_: &Served, _: &Site| Err::<OneSession, _>(stand_in_cause()))
        .check(&settings(free_port()))
        .expect_err("a verifier that cannot be built stops the start");
    assert_eq!(error.get().error_code(), "SERVE_014", "{error:?}");
    assert!(cause_codes(&error).contains(&"API_013"), "{error:?}");
    assert!(error.to_string().contains("the app"), "{error}");
}

#[test]
fn a_verifier_a_part_cannot_build_refuses_the_start_naming_the_part() {
    let error = site()
        .part(BrokenSessions)
        .check(&settings(free_port()))
        .expect_err("a verifier that cannot be built stops the start");
    assert_eq!(error.get().error_code(), "SERVE_014", "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
    assert!(cause_codes(&error).contains(&"API_013"), "{error:?}");
    let message = error.to_string();
    assert!(
        message.contains("the part session_verifier::BrokenSessions"),
        "{message}"
    );
}

#[test]
fn a_check_of_an_async_state_app_leaves_its_verifier_unbuilt() {
    site()
        .part(CookieSessions)
        .async_state(|_: Served| async { Ok::<_, AnyError>(Site { greeting: "never" }) })
        .verifier(|_: &Served, _: &Site| -> Result<OneSession, AnyError> {
            panic!("a check builds no verifier without a state")
        })
        .check(&settings(free_port()))
        .unwrap_or_else(|error| panic!("{error:?}"));
}

#[tokio::test]
async fn an_app_reading_no_cookie_serves_as_before() {
    let answers = ask(
        || {
            App::new("www").pages(register_front_page).state(|_| {
                Ok(Site {
                    greeting: "welcome",
                })
            })
        },
        "/",
        &[None],
    )
    .await;
    let [(status, page)] = answers.as_slice() else {
        panic!("one answer, got {answers:?}");
    };
    assert_eq!(*status, StatusCode::OK, "{page}");
    assert!(page.contains("welcome"), "{page}");
}
