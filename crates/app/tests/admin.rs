//! The admin port of an app served on loopback: health, readiness with its named probes, and
//! `/metrics`.

use std::error::Error as StdError;
use std::fs::write;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use fundamental_app::{App, AppPart, Served};
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, Environment, ProbeFuture, ReadinessProbe};
use fundamental_macros::Error;
use fundamental_runtime::MetricsRenderer;
use fundamental_server::{Router, ServerConfig};
use reqwest::StatusCode;
use tokio::sync::oneshot;
use tokio::time::sleep;
use tokio::{select, spawn};
use tracing::debug;
use tracing_test::traced_test;

/// Why a test probe's dependency cannot serve.
#[derive(Debug, Error)]
enum DependencyError {
    #[error(code = "TEST_001", message = "the dependency is down", status = 503)]
    Down,
}

/// A probe named `name` whose dependency is up or down as `up` says.
struct Dependency {
    name: &'static str,
    up: bool,
}

impl ReadinessProbe for Dependency {
    fn name(&self) -> &'static str {
        self.name
    }

    fn check(&self) -> ProbeFuture<'_> {
        let up = self.up;
        Box::pin(async move {
            if up {
                Ok(())
            } else {
                Err(AnyError::new(DependencyError::Down))
            }
        })
    }
}

/// A part adding the metric `parcels_sent_total` and the probes `probes` names, each up or down.
struct Parcels {
    probes: Vec<(&'static str, bool)>,
}

impl AppPart<()> for Parcels {
    fn install(
        &self,
        _served: &Served,
        router: Router<()>,
        server: ServerConfig,
    ) -> Result<(Router<()>, ServerConfig), AnyError> {
        Ok((router, server))
    }

    fn probes(&self, _served: &Served) -> Result<Vec<Box<dyn ReadinessProbe>>, AnyError> {
        Ok(self
            .probes
            .iter()
            .map(|&(name, up)| Box::new(Dependency { name, up }) as Box<dyn ReadinessProbe>)
            .collect())
    }

    fn metrics(&self, _served: &Served) -> Result<Vec<MetricsRenderer>, AnyError> {
        let parcels: MetricsRenderer =
            Arc::new(|| Ok("# TYPE parcels_sent_total counter\nparcels_sent_total 3\n".to_owned()));
        Ok(vec![parcels])
    }
}

/// A loopback port nothing listens on.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .expect("a free loopback port")
}

/// The app `www` running only its admin listener, on `port`.
fn settings(port: u16) -> AppSettings {
    let dir = tempfile::tempdir().expect("a directory");
    let manifest = dir.path().join(AppSettings::MANIFEST);
    write(
        &manifest,
        format!(
            "[server]\ntls = \"terminated_upstream\"\n[apps.www]\nadmin = {{ host = \"127.0.0.1\", port = {port} }}\n"
        ),
    )
    .expect("written");
    AppSettings::load_in("www", &manifest, Environment::Development).expect("the manifest loads")
}

/// The status and body of `path` on the admin port of the app `make` builds, the app stopped
/// cleanly once it answered.
///
/// A port is picked free and released before the app binds it, so another test may take it in
/// between; the whole serve is then tried again on another port with an app built afresh.
async fn admin_answer(make: impl Fn() -> App<()>, path: &str) -> (StatusCode, String) {
    for _ in 0..5 {
        let port = free_port();
        if let Some(answer) = answer_once(make(), port, path).await {
            return answer;
        }
        debug!(
            port,
            "another test took the port first, so another is picked"
        );
    }
    panic!("no free port could be bound in five tries");
}

/// The answer to `path` from `app` serving its admin listener on `port`; `None` when the app
/// could not bind `port`.
async fn answer_once(app: App<()>, port: u16, path: &str) -> Option<(StatusCode, String)> {
    let (stop, stopped) = oneshot::channel::<()>();
    let mut served = spawn(async move {
        app.serve_until(&settings(port), async move {
            if stopped.await.is_err() {
                debug!("the stop sender was dropped, so the app stops");
            }
        })
        .await
    });
    let answer = select! {
        answer = fetch(port, path) => answer,
        outcome = &mut served => {
            bound(outcome.expect("the app's task ends"))?;
            panic!("the app stopped before it was told to");
        }
    };
    let still_serving = stop.send(()).is_ok();
    bound(served.await.expect("the app's task ends"))?;
    assert!(still_serving, "the app stopped before it was told to");
    Some(answer)
}

/// `Some` when a serve ended cleanly, `None` when it could not bind its port.
///
/// # Panics
/// On any other failure, which the test reports.
fn bound(outcome: Result<(), AnyError>) -> Option<()> {
    match outcome {
        Ok(()) => Some(()),
        Err(error) if taken(&error) => None,
        Err(error) => panic!("{error:?}"),
    }
}

/// Whether `error`, or a cause in its chain, is a listener's failure to bind its address.
fn taken(error: &AnyError) -> bool {
    let mut link: Option<&(dyn StdError + 'static)> = Some(error);
    while let Some(current) = link {
        if current
            .downcast_ref::<AnyError>()
            .is_some_and(|carried| carried.get().error_code() == "API_010")
        {
            return true;
        }
        link = current.source();
    }
    false
}

/// The status and body of `path` on `port`, once a listener answers it.
async fn fetch(port: u16, path: &str) -> (StatusCode, String) {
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
        sleep(Duration::from_millis(50)).await;
    }
    panic!("the admin listener on {port} never answered");
}

#[tokio::test]
async fn metrics_render_the_framework_metrics_and_a_parts_own() {
    let (status, body) = admin_answer(
        || {
            App::new("www")
                .version("1.2.3")
                .part(Parcels { probes: Vec::new() })
        },
        "/metrics",
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.contains("fundamental_app_info{app=\"www\",version=\"1.2.3\"} 1"),
        "{body}"
    );
    assert!(body.contains("parcels_sent_total 3"), "{body}");
}

#[tokio::test]
#[traced_test]
async fn a_failing_probe_a_part_adds_makes_readiness_name_it() {
    let (status, body) = admin_answer(
        || {
            App::new("www").part(Parcels {
                probes: vec![("carrier", false), ("ledger", true)],
            })
        },
        "/ready",
    )
    .await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body.contains("ADMIN_001"), "{body}");
    assert!(body.contains("carrier"), "{body}");
    assert!(
        !body.contains("ledger"),
        "only the failing probe is named: {body}"
    );
    assert!(logs_contain("readiness probe failed"));
    assert!(logs_contain("probe=\"carrier\""));
    assert!(!logs_contain("probe=\"ledger\""));
}

#[tokio::test]
#[traced_test]
async fn every_failing_probe_the_builder_and_a_part_add_is_named() {
    let (status, body) = admin_answer(
        || {
            App::new("www")
                .probe(|_: &Served| {
                    Ok::<_, AnyError>(Dependency {
                        name: "vault",
                        up: false,
                    })
                })
                .part(Parcels {
                    probes: vec![("carrier", false)],
                })
        },
        "/ready",
    )
    .await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body.contains("vault"), "{body}");
    assert!(body.contains("carrier"), "{body}");
    assert!(logs_contain("probe=\"vault\""));
    assert!(logs_contain("probe=\"carrier\""));
}

#[tokio::test]
async fn with_every_probe_passing_readiness_is_ready() {
    let (status, body) = admin_answer(
        || {
            App::new("www")
                .probe(|_: &Served| {
                    Ok::<_, AnyError>(Dependency {
                        name: "vault",
                        up: true,
                    })
                })
                .part(Parcels {
                    probes: vec![("carrier", true)],
                })
        },
        "/ready",
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains("\"status\":\"ready\""), "{body}");
    assert!(body.contains("\"vault\":\"ok\""), "{body}");
    assert!(body.contains("\"carrier\":\"ok\""), "{body}");
}

#[tokio::test]
async fn an_app_that_registers_nothing_is_ready_with_no_probes() {
    let (status, body) = admin_answer(|| App::new("www"), "/ready").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains("\"status\":\"ready\""), "{body}");
    assert!(body.contains("\"probes\":{}"), "{body}");
}

#[tokio::test]
async fn an_app_that_registers_nothing_stays_live() {
    let (status, body) = admin_answer(|| App::new("www"), "/health").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains("\"status\":\"ok\""), "{body}");
}

#[tokio::test]
async fn an_app_that_registers_nothing_scrapes_only_the_framework_metrics() {
    let (status, body) = admin_answer(|| App::new("www"), "/metrics").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.contains("fundamental_app_info{app=\"www\",version=\"0.0.0\"} 1"),
        "{body}"
    );
    assert!(!body.contains("parcels_sent_total"), "{body}");
}

#[test]
fn two_probes_sharing_a_name_are_refused_at_start_up() {
    let error = App::<()>::new("www")
        .probe(|_: &Served| {
            Ok::<_, AnyError>(Dependency {
                name: "carrier",
                up: true,
            })
        })
        .part(Parcels {
            probes: vec![("carrier", true)],
        })
        .check(&settings(free_port()))
        .expect_err("readiness could not tell the two apart");

    assert_eq!(error.get().error_code(), "SERVE_007", "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
    assert!(
        error.get().display_message().contains("carrier"),
        "{error:?}"
    );
}

/// Why a test part's renderer could not render.
#[derive(Debug, Error)]
enum LedgerError {
    #[error(code = "TEST_002", message = "the ledger could not be read")]
    Unread,
}

/// A part whose metrics renderer always fails.
struct BrokenLedger;

impl AppPart<()> for BrokenLedger {
    fn install(
        &self,
        _served: &Served,
        router: Router<()>,
        server: ServerConfig,
    ) -> Result<(Router<()>, ServerConfig), AnyError> {
        Ok((router, server))
    }

    fn metrics(&self, _served: &Served) -> Result<Vec<MetricsRenderer>, AnyError> {
        let ledger: MetricsRenderer = Arc::new(|| Err(AnyError::new(LedgerError::Unread)));
        Ok(vec![ledger])
    }
}

#[tokio::test]
#[traced_test]
async fn a_renderer_that_fails_fails_the_scrape_and_is_logged() {
    let (status, body) = admin_answer(|| App::new("www").part(BrokenLedger), "/metrics").await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert!(logs_contain("the metrics scrape failed"));
    assert!(logs_contain("TEST_002"));
}

/// Why a test's probe or renderer could not be built from what the app is served with.
#[derive(Debug, Error)]
enum UnbuiltError {
    #[error(
        code = "TEST_003",
        message = "the dependency's client could not be built"
    )]
    Unbuilt,
}

/// A part whose probes or metrics, as `probes` and `metrics` say, cannot be built.
struct Unbuildable {
    probes: bool,
    metrics: bool,
}

impl AppPart<()> for Unbuildable {
    fn install(
        &self,
        _served: &Served,
        router: Router<()>,
        server: ServerConfig,
    ) -> Result<(Router<()>, ServerConfig), AnyError> {
        Ok((router, server))
    }

    fn probes(&self, _served: &Served) -> Result<Vec<Box<dyn ReadinessProbe>>, AnyError> {
        if self.probes {
            Err(AnyError::new(UnbuiltError::Unbuilt))
        } else {
            Ok(Vec::new())
        }
    }

    fn metrics(&self, _served: &Served) -> Result<Vec<MetricsRenderer>, AnyError> {
        if self.metrics {
            Err(AnyError::new(UnbuiltError::Unbuilt))
        } else {
            Ok(Vec::new())
        }
    }
}

#[test]
fn a_probe_the_builder_cannot_build_refuses_the_start_with_its_error() {
    let error = App::<()>::new("www")
        .probe(|_: &Served| Err::<Dependency, _>(UnbuiltError::Unbuilt))
        .check(&settings(free_port()))
        .expect_err("the probe could not be built");

    assert_eq!(error.get().error_code(), "TEST_003", "{error:?}");
}

#[test]
fn probes_a_part_cannot_build_refuse_the_start_with_its_error() {
    let error = App::<()>::new("www")
        .part(Unbuildable {
            probes: true,
            metrics: false,
        })
        .check(&settings(free_port()))
        .expect_err("the part's probes could not be built");

    assert_eq!(error.get().error_code(), "TEST_003", "{error:?}");
}

#[test]
fn metrics_a_part_cannot_build_refuse_the_start_with_its_error() {
    let error = App::<()>::new("www")
        .part(Unbuildable {
            probes: false,
            metrics: true,
        })
        .check(&settings(free_port()))
        .expect_err("the part's renderers could not be built");

    assert_eq!(error.get().error_code(), "TEST_003", "{error:?}");
}
