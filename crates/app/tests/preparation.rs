//! A part's preparation, run once the router is built and before any listener opens.

use std::fs::write;
use std::io;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use fundamental_app::{App, AppPart, PrepareFuture, Served};
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, Environment};
use fundamental_macros::Error;
use fundamental_server::{HttpContext, Route, Router, ServerConfig, ServerError};
use reqwest::StatusCode;
use tempfile::tempdir;
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tracing::debug;
use tracing_test::traced_test;

use support::{cause_codes, free_port};

mod support;

/// What the address registry the test part prepares holds once prepared.
type Registry = Arc<OnceLock<String>>;

/// What each recording part saw when it was prepared, in the order it was prepared.
type Log = Arc<Mutex<Vec<String>>>;

/// Why the test part could not be prepared.
#[derive(Debug, Error)]
enum RegistryError {
    #[error(
        code = "TEST_001",
        message = "the address registry could not be loaded"
    )]
    Unloaded {
        #[source]
        source: io::Error,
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
            sleep(Duration::from_millis(50)).await;
            let pages = router.map(Router::page_paths).unwrap_or_default().join(" ");
            if self.registry.set(format!("prepared: {pages}")).is_err() {
                debug!("the registry was prepared by an earlier serve, so it is kept");
            }
            Ok(())
        })
    }
}

/// A part whose preparation fails, once it has tried to reach the web listener on `port`.
struct Unloadable {
    port: u16,
    reached: Arc<OnceLock<io::ErrorKind>>,
}

impl Unloadable {
    /// The part, trying `port` while it is prepared.
    fn on(port: u16) -> Self {
        Self {
            port,
            reached: Arc::default(),
        }
    }
}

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
        Box::pin(async move {
            let kind = match TcpStream::connect(("127.0.0.1", self.port)).await {
                Ok(_) => io::ErrorKind::Other,
                Err(error) => error.kind(),
            };
            if self.reached.set(kind).is_err() {
                debug!(
                    ?kind,
                    "the web port was tried by an earlier serve, so its answer is kept"
                );
            }
            Err(RegistryError::Unloaded {
                source: io::Error::other("registry.test refused the connection"),
            }
            .into())
        })
    }
}

/// A part that writes its `name` and whether it was handed a router to `log` when prepared.
struct Recorder {
    name: &'static str,
    log: Log,
}

impl AppPart<()> for Recorder {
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
        router: Option<&'a Router<()>>,
    ) -> PrepareFuture<'a> {
        Box::pin(async move {
            self.log
                .lock()
                .expect("the log is not poisoned")
                .push(format!("{} router={}", self.name, router.is_some()));
            Ok(())
        })
    }
}

fn register_pages(router: Router<()>) -> Result<Router<()>, ServerError> {
    router.route(Route::html("/", |_: HttpContext<()>| async {
        Ok("<h1>Hi</h1>".to_owned())
    }))
}

/// The app `www`, its `[apps.www]` section holding `surfaces`, from a manifest in a directory
/// dropped once loaded.
fn settings_with(surfaces: &str) -> AppSettings {
    let dir = tempdir().expect("a directory");
    let manifest = dir.path().join(AppSettings::MANIFEST);
    write(
        &manifest,
        format!("[server]\ntls = \"terminated_upstream\"\n[apps.www]\n{surfaces}"),
    )
    .expect("written");
    AppSettings::load_in("www", &manifest, Environment::Development).expect("the manifest loads")
}

/// The app `www`, its web listener on `port`.
fn settings(port: u16) -> AppSettings {
    settings_with(&format!(
        "web = {{ host = \"127.0.0.1\", port = {port} }}\n"
    ))
}

/// `app` serving as `settings` configure it until the returned sender is sent to or dropped.
fn serve_as(
    app: App<()>,
    settings: AppSettings,
) -> (oneshot::Sender<()>, JoinHandle<Result<(), AnyError>>) {
    let (stop, stopped) = oneshot::channel::<()>();
    let served = tokio::spawn(async move {
        app.serve_until(&settings, async move {
            if stopped.await.is_err() {
                debug!("the stop sender was dropped, so the app stops");
            }
        })
        .await
    });
    (stop, served)
}

/// `app` serving its web listener on `port` until the returned sender is sent to or dropped.
fn serve(app: App<()>, port: u16) -> (oneshot::Sender<()>, JoinHandle<Result<(), AnyError>>) {
    serve_as(app, settings(port))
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
        sleep(Duration::from_millis(20)).await;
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
        stop_cleanly(stop, served).await;
        return answer;
    }
    panic!("no free port could be bound in five tries");
}

/// Tells the app serving as `served` to stop with `stop`, and waits for it to stop cleanly.
async fn stop_cleanly(stop: oneshot::Sender<()>, served: JoinHandle<Result<(), AnyError>>) {
    if stop.send(()).is_err() {
        debug!("the app stopped before it was told to; its outcome says why");
    }
    served
        .await
        .expect("the app's task ends")
        .expect("the app stops cleanly");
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
    let port = free_port();
    let unloadable = Unloadable::on(port);
    let reached = Arc::clone(&unloadable.reached);
    let app = App::new("www")
        .pages(register_pages)
        .state(|_| Ok(()))
        .part(unloadable);
    let (_stop, served) = serve(app, port);

    let error = served
        .await
        .expect("the app's task ends")
        .expect_err("a part that cannot be prepared stops the start");

    assert_eq!(
        reached.get(),
        Some(&io::ErrorKind::ConnectionRefused),
        "the web port is closed while the part is prepared"
    );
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

#[tokio::test]
async fn parts_are_prepared_in_the_order_they_were_added_until_one_fails() {
    let log = Log::default();
    let recorder = |name| Recorder {
        name,
        log: Arc::clone(&log),
    };
    let port = free_port();
    let app = App::new("www")
        .pages(register_pages)
        .state(|_| Ok(()))
        .part(recorder("first"))
        .part(recorder("second"))
        .part(Unloadable::on(port))
        .part(recorder("third"));
    let (_stop, served) = serve(app, port);

    let error = served
        .await
        .expect("the app's task ends")
        .expect_err("the third part stops the start");

    assert_eq!(cause_codes(&error), ["SERVE_015", "TEST_001"], "{error:?}");
    assert_eq!(
        *log.lock().expect("the log is not poisoned"),
        ["first router=true", "second router=true"]
    );
}

#[tokio::test]
async fn a_part_is_handed_no_router_when_the_process_runs_no_web_listener() {
    let log = Log::default();
    let app = App::new("www")
        .state(|_| Ok(()))
        .part(Recorder {
            name: "only",
            log: Arc::clone(&log),
        })
        .part(Unloadable::on(free_port()));
    let settings = settings_with(&format!(
        "admin = {{ host = \"127.0.0.1\", port = {} }}\n",
        free_port()
    ));
    let (_stop, served) = serve_as(app, settings);

    let error = served
        .await
        .expect("the app's task ends")
        .expect_err("the second part stops the start");

    assert_eq!(cause_codes(&error), ["SERVE_015", "TEST_001"], "{error:?}");
    assert_eq!(
        *log.lock().expect("the log is not poisoned"),
        ["only router=false"]
    );
}

#[test]
#[traced_test]
fn a_check_never_prepares_a_part() {
    let log = Log::default();
    let unloadable = Unloadable::on(free_port());
    let reached = Arc::clone(&unloadable.reached);
    let app = App::new("www")
        .pages(register_pages)
        .state(|_| Ok(()))
        .part(Recorder {
            name: "only",
            log: Arc::clone(&log),
        })
        .part(unloadable);

    app.check(&settings(free_port()))
        .expect("a part whose preparation would fail passes a check");

    assert!(log.lock().expect("the log is not poisoned").is_empty());
    assert_eq!(reached.get(), None, "the failing part was never prepared");
    assert!(!logs_contain("the part is prepared"));
}
