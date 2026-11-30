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
use fundamental_web::SiteIcon;
use reqwest::StatusCode;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tracing::debug;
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
    settings_with(&format!(
        "web = {{ host = \"127.0.0.1\", port = {port} }}\n"
    ))
}

/// The app `www`, its `[apps.www]` section holding `surfaces`, from a manifest in a directory
/// dropped once loaded.
fn settings_with(surfaces: &str) -> AppSettings {
    let dir = tempfile::tempdir().expect("a directory");
    let manifest = dir.path().join(AppSettings::MANIFEST);
    std::fs::write(
        &manifest,
        format!("[server]\ntls = \"terminated_upstream\"\n[apps.www]\n{surfaces}"),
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
            // A dropped sender stops the app as a sent one does, so either outcome is a stop.
            if stopped.await.is_err() {
                debug!("the stop sender was dropped, so the app stops");
            }
        })
        .await
    });
    (stop, served)
}

/// The body of `/` served by the app `make` builds for a free port, the app stopped cleanly
/// once it answered.
///
/// A port is picked free and released before the app binds it, so another test may take it in
/// between; the app then fails to bind, and the whole serve is tried again on another port with
/// an app built afresh.
async fn serve_front_page(make: impl Fn(u16) -> App<Greeting>) -> String {
    for _ in 0..5 {
        let port = free_port();
        if let Some(page) = serve_once(make(port), port).await {
            return page;
        }
        debug!(
            port,
            "another test took the port first, so another is picked"
        );
    }
    panic!("no free port could be bound in five tries");
}

/// The body of `/` served by `app` on `port`, the app stopped cleanly once it answered; `None`
/// when the app could not bind `port`.
///
/// The page is asked for while the serve runs, so a serve that ends first is seen at once, and
/// an answer counts only once the serve is known to have bound the port, since another app
/// holding it may have given it.
async fn serve_once(app: App<Greeting>, port: u16) -> Option<String> {
    let (stop, mut served) = serve(app, port);
    let (status, page) = tokio::select! {
        answer = front_page(port) => answer,
        outcome = &mut served => {
            bound(outcome.expect("the app's task ends"))?;
            panic!("the app stopped before it was told to");
        }
    };
    // A failed send means the app already stopped; its outcome, awaited next, says why.
    let still_serving = stop.send(()).is_ok();
    bound(served.await.expect("the app's task ends"))?;
    assert!(still_serving, "the app stopped before it was told to");
    assert!(status.is_success(), "{status}");
    Some(page)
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

/// Whether `error`, or a cause in its chain, is a listener's failure to bind its address
/// (`API_010`, [`ServerError::Bind`]).
fn taken(error: &AnyError) -> bool {
    let mut link: Option<&(dyn std::error::Error + 'static)> = Some(error);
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

/// Asserts from the logs a test's `logs_contain` reads that the app's runtime never started, so
/// no listener opened.
///
/// Read from the logs rather than by probing the port, which another test may bind meanwhile.
fn assert_no_listener_opened(logs_contain: impl Fn(&str) -> bool) {
    assert!(logs_contain("the app stopped"));
    assert!(
        !logs_contain("serving the app"),
        "the runtime, and so every listener, never started"
    );
}

/// The status and body of `/` on `port`, once a listener answers it.
async fn front_page(port: u16) -> (StatusCode, String) {
    let client = reqwest::Client::new();
    for _ in 0..100 {
        if let Ok(response) = client.get(format!("http://127.0.0.1:{port}/")).send().await {
            let status = response.status();
            return (status, response.text().await.expect("a body"));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the web listener on {port} never answered");
}

#[tokio::test]
#[traced_test]
async fn an_app_builds_its_state_asynchronously_and_serves_a_page_over_it() {
    let open_while_building = Arc::new(AtomicBool::new(false));

    let page = serve_front_page(|port| {
        open_while_building.store(false, Ordering::SeqCst);
        let seen = Arc::clone(&open_while_building);
        App::new("www")
            .pages(register_pages)
            .async_state(move |served| greeting(served, port, Arc::clone(&seen)))
    })
    .await;

    assert!(page.contains("hello from www"), "{page}");
    assert!(
        !open_while_building.load(Ordering::SeqCst),
        "no listener opens before the state is built"
    );
    logs_assert(|lines: &[&str]| {
        let built: Vec<_> = lines
            .iter()
            .filter(|line| line.contains("the app's state is built"))
            .collect();
        match built.as_slice() {
            [line]
                if line.contains("serve{")
                    && line.contains("app=\"www\"")
                    && line.contains("source=\"awaited\"")
                    && line.contains("elapsed=") =>
            {
                Ok(())
            }
            _ => Err(format!(
                "one build line in the serve span, with its source and time, got {built:?}"
            )),
        }
    });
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
    assert_no_listener_opened(logs_contain);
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
    let page = serve_front_page(|_| {
        App::new("www")
            .pages(register_pages)
            .state(|served| Ok(Greeting(format!("hello from {}", served.settings().name()))))
    })
    .await;

    assert!(page.contains("hello from www"), "{page}");
}

#[test]
#[traced_test]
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
    assert!(logs_contain(
        "the check leaves the app's state unbuilt, as building it does I/O"
    ));
    assert!(logs_contain("source=\"awaited\""));
}

/// An app whose `state` and `async_state` are both given, in the order `sync_last` names, each
/// counting its builds in its own counter.
fn app_with_both(
    sync_last: bool,
    sync_built: &Arc<AtomicUsize>,
    async_built: &Arc<AtomicUsize>,
) -> App<Greeting> {
    let (sync_built, async_built) = (Arc::clone(sync_built), Arc::clone(async_built));
    let sync = move |_: &Served| {
        sync_built.fetch_add(1, Ordering::SeqCst);
        Ok(Greeting("built at once".to_owned()))
    };
    let awaited = move |_: Served| {
        async_built.fetch_add(1, Ordering::SeqCst);
        async { Ok::<_, AnyError>(Greeting("awaited".to_owned())) }
    };
    let app = App::new("www").pages(register_pages);
    if sync_last {
        app.async_state(awaited).state(sync)
    } else {
        app.state(sync).async_state(awaited)
    }
}

#[test]
fn a_state_given_after_an_async_state_replaces_it() {
    let (sync_built, async_built) = (Arc::default(), Arc::default());
    app_with_both(true, &sync_built, &async_built)
        .check(&settings(free_port()))
        .unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(sync_built.load(Ordering::SeqCst), 1, "the check builds it");
    assert_eq!(async_built.load(Ordering::SeqCst), 0);
}

#[test]
fn an_async_state_given_after_a_state_replaces_it() {
    let (sync_built, async_built) = (Arc::default(), Arc::default());
    app_with_both(false, &sync_built, &async_built)
        .check(&settings(free_port()))
        .unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(sync_built.load(Ordering::SeqCst), 0, "replaced");
    assert_eq!(async_built.load(Ordering::SeqCst), 0, "a check does no I/O");
}

#[tokio::test]
async fn the_state_given_last_is_the_one_served() {
    let (sync_built, async_built): (Arc<AtomicUsize>, Arc<AtomicUsize>) =
        (Arc::default(), Arc::default());
    let page = serve_front_page(|_| {
        sync_built.store(0, Ordering::SeqCst);
        async_built.store(0, Ordering::SeqCst);
        app_with_both(false, &sync_built, &async_built)
    })
    .await;
    assert!(page.contains("awaited"), "{page}");
    assert_eq!(sync_built.load(Ordering::SeqCst), 0, "replaced");
    assert_eq!(
        async_built.load(Ordering::SeqCst),
        1,
        "built once per serve"
    );
}

#[test]
fn a_check_refuses_an_app_with_pages_and_no_state() {
    let error = App::<Greeting>::new("www")
        .pages(register_pages)
        .check(&settings(free_port()))
        .expect_err("pages need a state to be served over");
    assert_eq!(error.get().error_code(), "SERVE_002", "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
}

#[tokio::test]
#[traced_test]
async fn a_serve_of_an_app_with_pages_and_no_state_stops_before_any_listener_opens() {
    let port = free_port();
    let (_stop, served) = serve(App::new("www").pages(register_pages), port);

    let error = served
        .await
        .expect("the app's task ends")
        .expect_err("pages need a state to be served over");

    assert_eq!(error.get().error_code(), "SERVE_002", "{error:?}");
    assert_no_listener_opened(logs_contain);
}

#[test]
fn a_check_of_an_async_state_app_still_refuses_a_broken_api_registration() {
    let (web, api) = (free_port(), free_port());
    let error = App::new("www")
        .pages(register_pages)
        .api(|router: Router<Greeting>| {
            router
                .route(Route::html("/twice", |_: HttpContext<Greeting>| async {
                    Ok(String::new())
                }))?
                .route(Route::html("/twice", |_: HttpContext<Greeting>| async {
                    Ok(String::new())
                }))
        })
        .async_state(|_: Served| async { Ok::<_, AnyError>(Greeting("never".to_owned())) })
        .check(&settings_with(&format!(
            "web = {{ host = \"127.0.0.1\", port = {web} }}\napi = {{ host = \"127.0.0.1\", port = {api} }}\n"
        )))
        .expect_err("a route registered twice is refused");
    assert_eq!(error.get().error_code(), "API_001", "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
    assert!(
        matches!(
            error.downcast_ref::<ServerError>(),
            Some(ServerError::RouteConflict { path, .. }) if path == "/twice"
        ),
        "{error:?}"
    );
}

/// An icon served at `/icon.svg`, a path [`register_pages_over_the_icon`] takes first.
const ICONS: [SiteIcon; 1] = [SiteIcon::new("/icon.svg", "image/svg+xml", b"<svg/>").typed()];

fn register_pages_over_the_icon(router: Router<Greeting>) -> Result<Router<Greeting>, ServerError> {
    register_pages(router)?.route(Route::html("/icon.svg", |_: HttpContext<Greeting>| async {
        Ok(String::new())
    }))
}

#[tokio::test]
#[traced_test]
async fn the_state_is_built_before_the_router_is_built_over_the_pages() {
    let built = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&built);
    // The shell, installed as the router is built over the pages, refuses the icon's path the
    // pages took, so the router fails to build, and it does so only once the state is built.
    let app = App::new("www")
        .pages(register_pages_over_the_icon)
        .icons(&ICONS)
        .async_state(move |_: Served| {
            counted.fetch_add(1, Ordering::SeqCst);
            async { Ok::<_, AnyError>(Greeting("built".to_owned())) }
        });
    let (_stop, served) = serve(app, free_port());

    let error = served
        .await
        .expect("the app's task ends")
        .expect_err("the router refuses the icon's taken path");

    assert_eq!(error.get().error_code(), "API_019", "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
    assert_eq!(
        built.load(Ordering::SeqCst),
        1,
        "the state was built before the router"
    );
    assert!(logs_contain("the app's state is built"));
    assert_no_listener_opened(logs_contain);
}

#[tokio::test]
async fn a_serve_on_a_port_already_bound_fails_to_bind_it() {
    let holder = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = holder.local_addr().expect("its address").port();
    let app = App::new("www")
        .pages(register_pages)
        .state(|_| Ok(Greeting("never served".to_owned())));
    let (_stop, served) = serve(app, port);

    let error = served
        .await
        .expect("the app's task ends")
        .expect_err("the port is held");

    assert!(taken(&error), "{error:?}");
    drop(holder);
}
