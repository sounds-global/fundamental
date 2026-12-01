//! A part's background surfaces, built from the app's state and run with its other surfaces.

use std::fs::write;
use std::future::pending;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fundamental_app::{App, AppPart, Served};
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, Environment};
use fundamental_macros::Error;
use fundamental_runtime::{DrainFuture, StartFuture, Surface, SurfaceGuard, WaitFuture};
use fundamental_server::{HttpContext, Route, Router, ServerConfig, ServerError};
use tempfile::tempdir;
use tokio::sync::{oneshot, watch};
use tokio::task::{JoinError, JoinHandle};
use tokio::time::{sleep, timeout};
use tracing::debug;
use tracing_test::traced_test;

use support::{cause_codes, free_port};

mod support;

/// What the test surfaces write as they run and stop, in order.
type Log = Arc<Mutex<Vec<String>>>;

/// The state the test app awaits: the greeting its heartbeat writes, and where it writes it.
#[derive(Clone)]
struct Beats {
    greeting: String,
    log: Log,
}

/// Why the test part's outbox could not start, or could not be built.
#[derive(Debug, Error)]
enum OutboxError {
    #[error(code = "TEST_002", message = "the outbox could not be opened")]
    Unopened {
        #[source]
        source: io::Error,
    },
}

/// Why the heartbeat could not be stopped cleanly.
#[derive(Debug, Error)]
enum HeartbeatError {
    #[error(
        code = "TEST_003",
        message = "the heartbeat's task could not be joined"
    )]
    Unjoined {
        #[source]
        source: JoinError,
    },
}

/// The `install` of a test part that adds nothing to the router or the server.
macro_rules! installs_nothing {
    () => {
        fn install(
            &self,
            _served: &Served,
            router: Router<Beats>,
            server: ServerConfig,
        ) -> Result<(Router<Beats>, ServerConfig), AnyError> {
            Ok((router, server))
        }
    };
}

/// A surface that writes the state's greeting once it starts and `stopped` once it is stopped.
struct Heartbeat {
    state: Beats,
}

impl Surface for Heartbeat {
    fn name(&self) -> &'static str {
        "heartbeat"
    }

    fn start(self: Box<Self>) -> StartFuture {
        Box::pin(async move {
            let (stop, stopped) = oneshot::channel::<()>();
            let task = tokio::spawn(beat(self.state, stopped));
            Ok(Box::new(HeartbeatGuard { stop, task }) as Box<dyn SurfaceGuard>)
        })
    }
}

/// The running heartbeat: told to stop through `stop`, its task awaited.
struct HeartbeatGuard {
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl SurfaceGuard for HeartbeatGuard {
    fn name(&self) -> &'static str {
        "heartbeat"
    }

    fn wait(&mut self) -> WaitFuture<'_> {
        Box::pin(pending())
    }

    fn stop(self: Box<Self>) -> DrainFuture {
        Box::pin(async move {
            if self.stop.send(()).is_err() {
                debug!("the heartbeat had already stopped");
            }
            self.task
                .await
                .map_err(|source| AnyError::new(HeartbeatError::Unjoined { source }))
        })
    }
}

/// A surface that cannot start.
struct Unopenable;

impl Surface for Unopenable {
    fn name(&self) -> &'static str {
        "outbox"
    }

    fn start(self: Box<Self>) -> StartFuture {
        Box::pin(async {
            Err(OutboxError::Unopened {
                source: io::Error::other("outbox.test refused the connection"),
            }
            .into())
        })
    }
}

/// Runs a heartbeat over the app's state in the background.
struct Pulse;

impl AppPart<Beats> for Pulse {
    installs_nothing!();

    fn background(
        &self,
        _served: &Served,
        state: &Beats,
    ) -> Result<Vec<Box<dyn Surface>>, AnyError> {
        Ok(vec![Box::new(Heartbeat {
            state: state.clone(),
        })])
    }
}

/// Runs an outbox in the background that cannot start.
struct Outbox;

impl AppPart<Beats> for Outbox {
    installs_nothing!();

    fn background(
        &self,
        _served: &Served,
        _state: &Beats,
    ) -> Result<Vec<Box<dyn Surface>>, AnyError> {
        Ok(vec![Box::new(Unopenable)])
    }
}

/// Cannot build its background surface.
struct Unbuildable;

impl AppPart<Beats> for Unbuildable {
    installs_nothing!();

    fn background(
        &self,
        _served: &Served,
        _state: &Beats,
    ) -> Result<Vec<Box<dyn Surface>>, AnyError> {
        Err(OutboxError::Unopened {
            source: io::Error::other("no outbox is configured"),
        }
        .into())
    }
}

/// Adds nothing beside its route.
struct Quiet;

impl AppPart<Beats> for Quiet {
    installs_nothing!();
}

/// Writes `state`'s greeting, then `stopped` once told to stop through `stopped`.
async fn beat(state: Beats, stopped: oneshot::Receiver<()>) {
    push(&state.log, &state.greeting);
    if stopped.await.is_err() {
        debug!("the heartbeat's guard was dropped, so it stops");
    }
    push(&state.log, "stopped");
}

fn push(log: &Log, line: &str) {
    log.lock()
        .expect("the log is not poisoned")
        .push(line.to_owned());
}

fn lines(log: &Log) -> Vec<String> {
    log.lock().expect("the log is not poisoned").clone()
}

fn register_pages(router: Router<Beats>) -> Result<Router<Beats>, ServerError> {
    router.route(Route::html("/", |_: HttpContext<Beats>| async {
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

/// The app `www`, its web listener on a free port.
fn settings() -> AppSettings {
    settings_with(&format!(
        "web = {{ host = \"127.0.0.1\", port = {} }}\n",
        free_port()
    ))
}

/// The app `www` serving its pages over a state awaited with `log`.
fn app(log: &Log) -> App<Beats> {
    let log = Arc::clone(log);
    App::new("www")
        .pages(register_pages)
        .async_state(move |_served| {
            let log = Arc::clone(&log);
            async move {
                sleep(Duration::from_millis(10)).await;
                Ok::<_, AnyError>(Beats {
                    greeting: "awaited hello".to_owned(),
                    log,
                })
            }
        })
}

/// `app` serving as `settings` configure it until the returned sender is sent `true`.
fn serve(
    app: App<Beats>,
    settings: AppSettings,
) -> (watch::Sender<bool>, JoinHandle<Result<(), AnyError>>) {
    let (stop, mut stopped) = watch::channel(false);
    let served = tokio::spawn(async move {
        app.serve_until(&settings, async move {
            if stopped.wait_for(|stop| *stop).await.is_err() {
                debug!("the stop sender was dropped, so the app stops");
            }
        })
        .await
    });
    (stop, served)
}

/// Waits until `log` holds `line`, at most two seconds.
async fn until_logged(log: &Log, line: &str) {
    timeout(Duration::from_secs(2), async {
        while !lines(log).iter().any(|logged| logged == line) {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{line:?} was never logged; got {:?}", lines(log)));
}

#[tokio::test]
#[traced_test]
async fn a_parts_background_surface_runs_over_the_async_state_until_the_app_stops() {
    let log = Log::default();
    let (stop, served) = serve(app(&log).part(Pulse), settings());

    until_logged(&log, "awaited hello").await;
    assert_eq!(lines(&log), ["awaited hello"], "it runs while the app runs");
    assert!(!served.is_finished(), "the app still serves");

    stop.send(true).expect("the app is still serving");
    served
        .await
        .expect("the app's task ends")
        .expect("the app stops cleanly");

    assert_eq!(lines(&log), ["awaited hello", "stopped"]);
    assert!(logs_contain("the part's background surfaces are built"));
    assert!(logs_contain("part=\"background::Pulse\""));
    assert!(logs_contain("surface=\"heartbeat\""));
}

#[tokio::test]
#[traced_test]
async fn a_background_surface_that_fails_to_start_stops_the_app_with_its_cause_logged_once() {
    let log = Log::default();
    let (_stop, served) = serve(app(&log).part(Outbox), settings());

    let error = timeout(Duration::from_secs(5), served)
        .await
        .expect("the app stops on its own")
        .expect("the app's task ends")
        .expect_err("a surface that cannot start stops the app");

    assert_eq!(cause_codes(&error), ["RUN_001", "TEST_002"], "{error:?}");
    assert!(error.to_string().contains("outbox"), "{error}");
    logs_assert(|lines: &[&str]| {
        let cause: Vec<_> = lines
            .iter()
            .filter(|line| line.contains("outbox.test refused the connection"))
            .collect();
        match cause.as_slice() {
            [line] if line.contains("the app stopped") && line.contains("RUN_001") => Ok(()),
            _ => Err(format!(
                "the cause on the one line that says the app stopped, got {cause:?}"
            )),
        }
    });
}

#[tokio::test]
#[traced_test]
async fn a_background_surface_that_cannot_be_built_stops_the_start_naming_the_part() {
    let log = Log::default();
    let (_stop, served) = serve(app(&log).part(Unbuildable), settings());

    let error = timeout(Duration::from_secs(5), served)
        .await
        .expect("the app stops on its own")
        .expect("the app's task ends")
        .expect_err("a part whose surface cannot be built stops the start");

    assert_eq!(cause_codes(&error), ["SERVE_016", "TEST_002"], "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
    assert!(!error.get().is_retryable());
    assert!(
        error.to_string().contains("background::Unbuildable"),
        "{error}"
    );
    assert!(!logs_contain("serving the app"), "no listener opened");
}

#[tokio::test]
#[traced_test]
async fn a_part_with_no_background_surfaces_serves_as_before() {
    let log = Log::default();
    let (stop, served) = serve(app(&log).part(Quiet), settings());

    timeout(Duration::from_secs(2), async {
        while !logs_contain("serving the app") {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the app serves");
    stop.send(true).expect("the app is still serving");
    served
        .await
        .expect("the app's task ends")
        .expect("the app stops cleanly");

    assert!(lines(&log).is_empty());
    assert!(!logs_contain("the part's background surfaces are built"));
}

#[test]
#[traced_test]
fn a_check_builds_no_background_surface_over_a_state_it_does_not_build() {
    let log = Log::default();

    app(&log)
        .part(Unbuildable)
        .check(&settings())
        .expect("a check never builds an awaited state, so no surface over it");

    assert!(logs_contain(
        "no state is built, so no part's background surfaces are built over it"
    ));
}

#[test]
fn a_check_builds_every_background_surface_over_a_ready_state() {
    let log = Log::default();
    let ready = {
        let log = Arc::clone(&log);
        App::new("www")
            .pages(register_pages)
            .state(move |_| {
                Ok(Beats {
                    greeting: "ready hello".to_owned(),
                    log: Arc::clone(&log),
                })
            })
            .part(Unbuildable)
    };

    let error = ready
        .check(&settings())
        .expect_err("a check builds a part's background surfaces over a ready state");

    assert_eq!(cause_codes(&error), ["SERVE_016", "TEST_002"], "{error:?}");
    assert!(lines(&log).is_empty(), "a check starts no surface");
}

#[test]
#[traced_test]
fn a_process_with_no_listener_over_the_state_warns_that_no_background_surface_runs() {
    let log = Log::default();
    let admin_only = settings_with(&format!(
        "admin = {{ host = \"127.0.0.1\", port = {} }}\n",
        free_port()
    ));

    App::new("www")
        .async_state(move |_served| {
            let log = Arc::clone(&log);
            async move {
                Ok::<_, AnyError>(Beats {
                    greeting: "awaited hello".to_owned(),
                    log,
                })
            }
        })
        .part(Pulse)
        .check(&admin_only)
        .expect("a process that builds no state builds no surface over it");

    logs_assert(|lines: &[&str]| {
        let warned = lines.iter().any(|line| {
            line.contains("WARN")
                && line.contains("no web or API listener runs, so the state is not built")
                && line.contains("background::Pulse")
        });
        if warned {
            Ok(())
        } else {
            Err("a warning naming the part that its background surfaces do not run".to_owned())
        }
    });
}

#[test]
#[traced_test]
fn a_process_with_a_listener_over_the_state_does_not_warn_of_skipped_background_surfaces() {
    let log = Log::default();

    app(&log)
        .part(Pulse)
        .check(&settings())
        .expect("the app checks");

    assert!(!logs_contain("no web or API listener runs"));
}
