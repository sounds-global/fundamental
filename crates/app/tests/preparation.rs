//! A part's preparation, run once the router is built and before any listener opens.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use fundamental_app::{App, AppPart, PrepareFuture, Served};
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, Environment};
use fundamental_macros::Error;
use fundamental_server::{HttpContext, Route, Router, ServerConfig, ServerError};
use reqwest::StatusCode;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tracing::debug;
use tracing_test::traced_test;

use support::{cause_codes, free_port};

mod support;

/// What the address registry the test part prepares holds once prepared.
type Registry = Arc<OnceLock<String>>;

/// Why the test part could not be prepared.
#[derive(Debug, Error)]
enum RegistryError {
    #[error(
        code = "TEST_001",
        message = "the address registry could not be loaded"
    )]
    Unloaded {
        #[source]
        source: std::io::Error,
    },
}

/// Serves `/addresses` from a registry it fills in its preparation, from the pages the
/// router it is handed serves.
struct Addresses {
    registry: Registry,
}

impl AppPart<()> for Addresses {
    fn install(
        &self,
        _served: &Served,
        router: Router<()>,
        server: ServerConfig,
    ) -> Result<(Router<()>, ServerConfig), AnyError> {
        let registry = Arc::clone(&self.registry);
        let router = router.route(Route::html("/addresses", move |_: HttpContext<()>| {
            let registry = Arc::clone(&registry);
            async move {
                Ok(registry
                    .get()
                    .cloned()
                    .unwrap_or_else(|| "unprepared".to_owned()))
            }
        }))?;
        Ok((router, server))
    }

    fn prepare<'a>(
        &'a self,
        _served: &'a Served,
        router: Option<&'a Router<()>>,
    ) -> PrepareFuture<'a> {
        Box::pin(async move {
            // Awaits as a registry loaded over the network would.
            tokio::time::sleep(Duration::from_millis(50)).await;
            let pages = router.map(Router::page_paths).unwrap_or_default().join(" ");
            let _ = self.registry.set(format!("prepared: {pages}"));
            Ok(())
        })
    }
}

/// A part whose preparation fails.
struct Unloadable;

impl AppPart<()> for Unloadable {
    fn install(
        &self,
        _served: &Served,
        router: Router<()>,
        server: ServerConfig,
    ) -> Result<(Router<()>, ServerConfig), AnyError> {
        Ok((router, server))
    }

    fn prepare<'a>(
        &'a self,
        _served: &'a Served,
        _router: Option<&'a Router<()>>,
    ) -> PrepareFuture<'a> {
        Box::pin(async {
            Err(RegistryError::Unloaded {
                source: std::io::Error::other("registry.test refused the connection"),
            }
            .into())
        })
    }
}

fn register_pages(router: Router<()>) -> Result<Router<()>, ServerError> {
    router.route(Route::html("/", |_: HttpContext<()>| async {
        Ok("<h1>Hi</h1>".to_owned())
    }))
}

/// The app `www`, its web listener on `port`, from a manifest in a directory dropped once loaded.
fn settings(port: u16) -> AppSettings {
    let dir = tempfile::tempdir().expect("a directory");
    let manifest = dir.path().join(AppSettings::MANIFEST);
    std::fs::write(
        &manifest,
        format!(
            "[server]\ntls = \"terminated_upstream\"\n[apps.www]\nweb = {{ host = \"127.0.0.1\", port = {port} }}\n"
        ),
    )
    .expect("written");
    AppSettings::load_in("www", &manifest, Environment::Development).expect("the manifest loads")
}

/// `app` serving on `port` until the returned sender is sent to or dropped.
fn serve(app: App<()>, port: u16) -> (oneshot::Sender<()>, JoinHandle<Result<(), AnyError>>) {
    let (stop, stopped) = oneshot::channel::<()>();
    let served = tokio::spawn(async move {
        app.serve_until(&settings(port), async move {
            if stopped.await.is_err() {
                debug!("the stop sender was dropped, so the app stops");
            }
        })
        .await
    });
    (stop, served)
}

/// The status and body of the first answer to `path` on `port`.
async fn first_answer(port: u16, path: &str) -> (StatusCode, String) {
    let client = reqwest::Client::new();
    for _ in 0..100 {
        if let Ok(response) = client
            .get(format!("http://127.0.0.1:{port}{path}"))
            .send()
            .await
        {
            let status = response.status();
            return (status, response.text().await.expect("a body"));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the web listener on {port} never answered");
}

/// The first answer to `/addresses` from the app `make` builds, served on a free port and
/// stopped cleanly once it answered; another port is tried when another test took this one.
async fn first_addresses(make: impl Fn() -> App<()>) -> (StatusCode, String) {
    for _ in 0..5 {
        let port = free_port();
        let (stop, mut served) = serve(make(), port);
        let answer = tokio::select! {
            answer = first_answer(port, "/addresses") => answer,
            outcome = &mut served => match outcome.expect("the app's task ends") {
                Err(error) if cause_codes(&error).contains(&"API_010") => continue,
                outcome => panic!("the app stopped before it was told to: {outcome:?}"),
            },
        };
        let _ = stop.send(());
        served
            .await
            .expect("the app's task ends")
            .expect("the app stops cleanly");
        return answer;
    }
    panic!("no free port could be bound in five tries");
}

#[tokio::test]
#[traced_test]
async fn a_parts_preparation_runs_before_the_first_request_is_answered() {
    let (status, body) = first_addresses(|| {
        App::new("www")
            .pages(register_pages)
            .state(|_| Ok(()))
            .part(Addresses {
                registry: Registry::default(),
            })
    })
    .await;

    assert!(status.is_success(), "{status}");
    assert_eq!(body, "prepared: / /addresses");
    assert!(logs_contain("the part is prepared"));
    assert!(logs_contain("part=\"preparation::Addresses\""));
}

#[tokio::test]
#[traced_test]
async fn a_failing_preparation_stops_the_start_before_any_listener_opens() {
    let app = App::new("www")
        .pages(register_pages)
        .state(|_| Ok(()))
        .part(Unloadable);
    let (_stop, served) = serve(app, free_port());

    let error = served
        .await
        .expect("the app's task ends")
        .expect_err("a part that cannot be prepared stops the start");

    assert_eq!(cause_codes(&error), ["SERVE_015", "TEST_001"], "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
    assert!(!error.get().is_retryable());
    assert!(
        error.to_string().contains("preparation::Unloadable"),
        "{error}"
    );
    assert!(
        !logs_contain("serving the app"),
        "the runtime, and so every listener, never started"
    );
    logs_assert(|lines: &[&str]| {
        let stopped: Vec<_> = lines
            .iter()
            .filter(|line| line.contains("the app stopped"))
            .collect();
        match stopped.as_slice() {
            [line]
                if line.contains("SERVE_015")
                    && line.contains("registry.test refused the connection") =>
            {
                Ok(())
            }
            _ => Err(format!(
                "one stop line with its code and cause, got {stopped:?}"
            )),
        }
    });
}
