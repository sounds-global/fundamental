//! An app's binary run from outside, its runtime settings applied by `run()`.
//!
//! The thread stack and the log directives configure the process itself: the runtime `run()`
//! builds and the telemetry `serve()` installs. So each case runs this test binary again as a
//! child process whose one test runs the app, and asserts on what the child's own telemetry
//! wrote and how it ended. A test subscriber in this process would stand in for exactly the
//! telemetry under test.

use std::hint::black_box;
use std::path::Path;
use std::process::{Command, ExitCode, Output};

use fundamental_app::{App, Served};
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, Environment};
use fundamental_macros::Error;
use fundamental_server::{HttpContext, Route, Router, ServerError};
use tracing::{info, warn};

/// The environment variable naming the case the child runs; unset outside a child.
const CASE: &str = "FUNDAMENTAL_RUNTIME_SETTINGS_CASE";
/// The child's one test, which runs the app as its case says.
const CHILD: &str = "the_app_run_by_a_child";
/// The stack each worker thread gets in the cases that set one: far above what the recursion needs.
const STACK: usize = 64 * 1024 * 1024;
/// How deep the recursion goes: about 4 MiB of frames, twice the runtime's default 2 MiB stack.
const DEPTH: usize = 512;
/// The bytes each recursion frame holds.
const FRAME: usize = 8 * 1024;

/// Why the child's state was never built: each case stops its start once it has shown its point.
#[derive(Debug, Error)]
enum Shown {
    #[error(code = "TEST_001", message = "the case has run")]
    Done,
    #[error(
        code = "TEST_002",
        message = "the recursion's task ended without returning"
    )]
    Unjoined {
        #[source]
        source: tokio::task::JoinError,
    },
}

fn register_pages(router: Router<()>) -> Result<Router<()>, ServerError> {
    router.route(Route::html("/", |_: HttpContext<()>| async {
        Ok(String::new())
    }))
}

/// Recurses `depth` frames, each holding [`FRAME`] bytes, on whichever thread runs it.
fn recurse(depth: usize) -> usize {
    let frame = black_box([0_u8; FRAME]);
    if depth == 0 {
        return usize::from(frame[0]);
    }
    recurse(depth - 1) + usize::from(black_box(frame)[depth % FRAME])
}

/// The child's state: a deep recursion on a worker thread, then an event at each of two levels;
/// the start then stops with [`Shown::Done`].
async fn state(_: Served) -> Result<(), AnyError> {
    let returned = tokio::spawn(async { recurse(DEPTH) })
        .await
        .map_err(|source| Shown::Unjoined { source })?;
    warn!(target: "runtime_settings_child", returned, "the recursion returned");
    log_at_two_levels();
    Err(Shown::Done.into())
}

/// One event at `info` and one at `warn`, for the directives to filter.
fn log_at_two_levels() {
    info!(target: "runtime_settings_child", "an info event");
    warn!(target: "runtime_settings_child", "a warn event");
}

/// The app each case runs, with the settings `case` names.
fn app(case: &str) -> App<()> {
    let app = App::new("www").pages(register_pages).async_state(state);
    match case {
        "stack" => app.thread_stack_size(STACK),
        "directives" | "serve" => app
            .thread_stack_size(STACK)
            .log_directives(["runtime_settings_child=warn"]),
        "invalid" => app.log_directives(["not a directive=!!"]),
        _ => app,
    }
}

/// Run as a child by the cases below, and only then: it runs the app as `CASE` says.
#[test]
#[ignore = "run only as the child process of this suite's cases"]
fn the_app_run_by_a_child() {
    let Ok(case) = std::env::var(CASE) else {
        return;
    };
    if case == "serve" {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_stack_size(STACK)
            .build()
            .expect("the caller's runtime builds");
        let outcome = runtime.block_on(app(&case).serve());
        eprintln!("served: {outcome:?}");
    } else {
        let code = app(&case).run();
        eprintln!("ran: {code:?}");
        // The child fails as the app's binary would.
        if code != ExitCode::SUCCESS {
            std::process::exit(1);
        }
    }
}

/// The child running `case`, in a directory whose `fun.toml` declares the app `www`.
fn child(case: &str) -> Output {
    let dir = tempfile::tempdir().expect("a directory");
    write_manifest(dir.path());
    Command::new(std::env::current_exe().expect("this test binary"))
        .args([
            CHILD,
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .current_dir(dir.path())
        .env(CASE, case)
        .env(Environment::ENV_VAR, "development")
        .env_remove("RUST_LOG")
        .output()
        .expect("the child runs")
}

fn write_manifest(dir: &Path) {
    std::fs::write(
        dir.join(AppSettings::MANIFEST),
        "[server]\ntls = \"terminated_upstream\"\n\
         [observability]\nlog_level = \"info\"\nlog_format = \"json\"\n\
         [apps.www]\nweb = { host = \"127.0.0.1\", port = 9 }\n",
    )
    .expect("written");
}

/// What the child wrote on its standard output and its standard error.
fn written(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn without_a_stack_setting_a_deep_recursion_overflows_a_worker_thread() {
    let output = child("default");
    let (stdout, stderr) = written(&output);

    assert!(!output.status.success(), "{stdout}\n{stderr}");
    assert!(stderr.contains("has overflowed its stack"), "{stderr}");
    assert!(!stdout.contains("the recursion returned"), "{stdout}");
}

#[test]
fn the_configured_stack_reaches_the_runtimes_worker_threads() {
    let output = child("stack");
    let (stdout, stderr) = written(&output);

    assert!(
        stdout.contains("the recursion returned"),
        "{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains(r#""thread_stack_size":67108864"#),
        "the runtime settings are logged: {stdout}"
    );
    assert!(stdout.contains("the app stopped"), "{stdout}");
    assert!(stderr.contains("www: SERVE_006"), "{stderr}");
}

#[test]
fn without_directives_the_configured_level_logs_every_event() {
    let output = child("stack");
    let (stdout, _) = written(&output);

    assert!(stdout.contains("an info event"), "{stdout}");
    assert!(stdout.contains("a warn event"), "{stdout}");
}

#[test]
fn the_log_directives_filter_events_as_given() {
    let output = child("directives");
    let (stdout, stderr) = written(&output);

    assert!(stdout.contains("a warn event"), "{stdout}\n{stderr}");
    assert!(!stdout.contains("an info event"), "{stdout}");
    assert!(stdout.contains("the app stopped"), "{stdout}");
}

#[test]
fn a_malformed_directive_refuses_the_start_naming_it() {
    let output = child("invalid");
    let (stdout, stderr) = written(&output);

    assert!(!output.status.success());
    assert!(stderr.contains("www: OBS_001"), "{stderr}");
    assert!(stderr.contains("not a directive=!!"), "{stderr}");
    assert!(!stdout.contains("an info event"), "{stdout}");
}

#[test]
fn serve_runs_from_a_runtime_the_caller_owns_with_the_directives_applied() {
    let output = child("serve");
    let (stdout, stderr) = written(&output);

    assert!(stdout.contains("a warn event"), "{stdout}\n{stderr}");
    assert!(!stdout.contains("an info event"), "{stdout}");
    assert!(stderr.contains("served: Err"), "{stderr}");
    assert!(stderr.contains("StateFailed"), "{stderr}");
}
