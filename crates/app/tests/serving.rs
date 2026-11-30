//! An app served on loopback, its state built before any listener opens.

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use fundamental_app::{App, Served};
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, Environment};
use fundamental_macros::Error;
use fundamental_server::{HttpContext, Route, Router, ServerError};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tracing_test::traced_test;

/// What every page of the test app greets its reader with.
#[derive(Clone)]
struct Greeting(String);

/// Why the test app's state could not be built.
#[derive(Debug, Error)]
enum VaultError {
    #[error(code = "TEST_001", message = "the vault could not be reached")]
    Unreachable {
        #[source]
        source: std::io::Error,
    },
}

fn register_pages(router: Router<Greeting>) -> Result<Router<Greeting>, ServerError> {
    router.route(Route::html("/", |ctx: HttpContext<Greeting>| async move {
        Ok(format!("<h1>{}</h1>", ctx.state().0))
    }))
}

/// The test app's state, awaited, noting in `opened` whether a listener on `port` was open.
async fn greeting(
    served: Served,
    port: u16,
    opened: Arc<AtomicBool>,
) -> Result<Greeting, AnyError> {
    tokio::task::yield_now().await;
    opened.fetch_or(listening(port), Ordering::SeqCst);
    Ok(Greeting(format!("hello from {}", served.settings().name())))
}

/// A loopback port nothing listens on.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .expect("a free loopback port")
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

fn listening(port: u16) -> bool {
    TcpStream::connect_timeout(
        &SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(200),
    )
    .is_ok()
}

/// `app` serving on `port` until the returned sender is sent to or dropped.
fn serve(app: App<Greeting>, port: u16) -> (oneshot::Sender<()>, JoinHandle<Result<(), AnyError>>) {
    let (stop, stopped) = oneshot::channel::<()>();
    let served = tokio::spawn(async move {
        app.serve_until(&settings(port), async move {
            let _ = stopped.await;
        })
        .await
    });
    (stop, served)
}

/// The body of `/` on `port`, once the web listener answers it.
async fn front_page(port: u16) -> String {
    let client = reqwest::Client::new();
    for _ in 0..100 {
        if let Ok(response) = client.get(format!("http://127.0.0.1:{port}/")).send().await {
            assert!(response.status().is_success(), "{}", response.status());
            return response.text().await.expect("a body");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the web listener on {port} never answered");
}

#[tokio::test]
async fn an_app_builds_its_state_asynchronously_and_serves_a_page_over_it() {
    let port = free_port();
    let open_while_building = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&open_while_building);
    let app = App::new("www")
        .pages(register_pages)
        .async_state(move |served| greeting(served, port, Arc::clone(&seen)));
    let (stop, served) = serve(app, port);

    let page = front_page(port).await;
    stop.send(()).expect("the app is still serving");
    served
        .await
        .expect("the app's task ends")
        .unwrap_or_else(|error| panic!("{error:?}"));

    assert!(page.contains("hello from www"), "{page}");
    assert!(
        !open_while_building.load(Ordering::SeqCst),
        "no listener opens before the state is built"
    );
}

#[tokio::test]
#[traced_test]
async fn a_failing_async_state_stops_the_start_before_any_listener_opens() {
    let port = free_port();
    let app = App::new("www")
        .pages(register_pages)
        .async_state(|_: Served| async {
            Err::<Greeting, _>(VaultError::Unreachable {
                source: std::io::Error::other("connection refused by vault.test"),
            })
        });
    let (_stop, served) = serve(app, port);

    let error = served
        .await
        .expect("the app's task ends")
        .expect_err("a state that cannot be built stops the start");

    assert_eq!(error.get().error_code(), "SERVE_006", "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
    assert!(!listening(port), "no listener opened");
    logs_assert(|lines: &[&str]| {
        let stopped: Vec<_> = lines
            .iter()
            .filter(|line| line.contains("the app stopped"))
            .collect();
        match stopped.as_slice() {
            [line]
                if line.contains("SERVE_006")
                    && line.contains("connection refused by vault.test") =>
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
async fn an_app_with_a_synchronous_state_serves_as_before() {
    let port = free_port();
    let app = App::new("www")
        .pages(register_pages)
        .state(|served| Ok(Greeting(format!("hello from {}", served.settings().name()))));
    let (stop, served) = serve(app, port);

    let page = front_page(port).await;
    stop.send(()).expect("the app is still serving");
    served
        .await
        .expect("the app's task ends")
        .unwrap_or_else(|error| panic!("{error:?}"));

    assert!(page.contains("hello from www"), "{page}");
}

#[test]
fn a_check_never_builds_an_async_state() {
    let built = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&built);
    App::new("www")
        .pages(register_pages)
        .async_state(move |_: Served| {
            counted.fetch_add(1, Ordering::SeqCst);
            async { Ok::<_, AnyError>(Greeting("never".to_owned())) }
        })
        .check(&settings(free_port()))
        .unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(built.load(Ordering::SeqCst), 0, "a check does no I/O");
}
