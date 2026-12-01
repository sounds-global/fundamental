//! An app's binary run from outside, its runtime settings applied by `run()` end to end.
//!
//! The thread stack configures the runtime `run()` builds, and a stack overflow aborts the
//! process, so each case runs this test binary again as a child process whose one test runs
//! the app, and asserts on the JSON events the child's telemetry wrote and how it ended. How
//! the log directives filter the telemetry `serve()` installs is asserted with a test
//! subscriber in the crate's own tests; the cases here show the same directives reach a
//! binary's real output.

use std::env::{current_exe, var};
use std::fs::write;
use std::hint::black_box;
use std::path::Path;
use std::process::{Command, ExitCode, Output, exit};

use fundamental_app::{App, Served};
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, Environment};
use fundamental_macros::Error;
use fundamental_server::{HttpContext, Route, Router, ServerError};
use serde_json::{Value, from_str};
use tempfile::tempdir;
use tokio::runtime::Builder;
use tokio::spawn;
use tokio::task::JoinError;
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
        source: JoinError,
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
    let returned = spawn(async { recurse(DEPTH) })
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
    let Ok(case) = var(CASE) else {
        return;
    };
    if case == "serve" {
        let runtime = Builder::new_multi_thread()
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
            exit(1);
        }
    }
}

/// The child running `case`, in a directory whose `fun.toml` declares the app `www`.
fn child(case: &str) -> Output {
    let dir = tempdir().expect("a directory");
    write_manifest(dir.path());
    Command::new(current_exe().expect("this test binary"))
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
    write(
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

/// The JSON events among what the child wrote on its standard output, past the test
/// harness's own lines.
fn events(stdout: &str) -> Vec<Value> {
    stdout
        .lines()
        .filter_map(|line| from_str::<Value>(line).ok())
        .filter(Value::is_object)
        .collect()
}

/// The first event whose `message` is `message`, when the child logged one.
fn event<'a>(events: &'a [Value], message: &str) -> Option<&'a Value> {
    events.iter().find(|event| event["message"] == message)
}

/// Whether the child logged `message` on the case's own target at `level`.
fn logged(events: &[Value], level: &str, message: &str) -> bool {
    event(events, message)
        .is_some_and(|event| event["target"] == "runtime_settings_child" && event["level"] == level)
}

#[test]
fn without_a_stack_setting_a_deep_recursion_overflows_a_worker_thread() {
    let output = child("default");
    let (stdout, stderr) = written(&output);
    let events = events(&stdout);

    assert!(!output.status.success(), "{stdout}\n{stderr}");
    assert!(stderr.contains("has overflowed its stack"), "{stderr}");
    assert!(
        event(&events, "the recursion returned").is_none(),
        "{stdout}"
    );
    assert!(
        event(&events, "the app's runtime settings").is_none(),
        "nothing new is logged without the settings: {stdout}"
    );
}

#[test]
fn the_configured_stack_reaches_the_runtimes_worker_threads() {
    let output = child("stack");
    let (stdout, stderr) = written(&output);
    let events = events(&stdout);

    assert!(
        logged(&events, "WARN", "the recursion returned"),
        "{stdout}\n{stderr}"
    );
    let settings = event(&events, "the app's runtime settings").expect("the settings are logged");
    assert_eq!(settings["level"], "INFO", "{settings}");
    assert_eq!(settings["thread_stack_size"], STACK, "{settings}");
    assert_eq!(settings["thread_stack_applied"], true, "{settings}");
    assert_eq!(
        event(&events, "the app stopped").map(|event| &event["level"]),
        Some(&Value::from("ERROR")),
        "{stdout}"
    );
    assert!(stderr.contains("www: SERVE_006"), "{stderr}");
}

#[test]
fn without_directives_the_configured_level_logs_every_event() {
    let output = child("stack");
    let (stdout, _) = written(&output);
    let events = events(&stdout);

    assert!(logged(&events, "INFO", "an info event"), "{stdout}");
    assert!(logged(&events, "WARN", "a warn event"), "{stdout}");
}

#[test]
fn the_log_directives_reach_the_binarys_output() {
    let output = child("directives");
    let (stdout, stderr) = written(&output);
    let events = events(&stdout);

    assert!(
        logged(&events, "WARN", "a warn event"),
        "{stdout}\n{stderr}"
    );
    assert!(event(&events, "an info event").is_none(), "{stdout}");
    assert!(event(&events, "the app stopped").is_some(), "{stdout}");
}

#[test]
fn a_malformed_directive_refuses_the_start_naming_it() {
    let output = child("invalid");
    let (stdout, stderr) = written(&output);

    assert!(!output.status.success());
    assert!(stderr.contains("www: OBS_001"), "{stderr}");
    assert!(stderr.contains("not a directive=!!"), "{stderr}");
    assert!(
        event(&events(&stdout), "an info event").is_none(),
        "{stdout}"
    );
}

#[test]
fn serve_runs_from_a_runtime_the_caller_owns_with_the_directives_applied() {
    let output = child("serve");
    let (stdout, stderr) = written(&output);
    let events = events(&stdout);

    assert!(
        logged(&events, "WARN", "a warn event"),
        "{stdout}\n{stderr}"
    );
    assert!(event(&events, "an info event").is_none(), "{stdout}");
    let settings = event(&events, "the app's runtime settings").expect("the settings are logged");
    assert_eq!(settings["thread_stack_applied"], false, "{settings}");
    assert_eq!(settings["runtime"], "the caller's runtime", "{settings}");
    assert!(stderr.contains("served: Err"), "{stderr}");
    assert!(stderr.contains("StateFailed"), "{stderr}");
}
