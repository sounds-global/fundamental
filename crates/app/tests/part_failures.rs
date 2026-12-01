//! A failing part hook comes back from the app naming the part and the hook.

use std::fs::write;
use std::future::pending;
use std::io;

use fundamental_app::{App, AppError, AppPart, Served};
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, Environment};
use fundamental_macros::Error;
use fundamental_server::{HttpContext, Route, Router, ServerConfig, ServerError};
use tempfile::tempdir;
use tracing_test::traced_test;

use support::{cause_codes, free_port};

mod support;

/// Why the test part refuses.
#[derive(Debug, Error)]
enum MailError {
    #[error(code = "TEST_001", message = "the mail relay could not be reached")]
    Unreachable {
        #[source]
        source: io::Error,
    },
}

/// The refusal every failing hook of [`Failing`] gives.
fn refusal() -> AnyError {
    MailError::Unreachable {
        source: io::Error::other("relay.test refused the connection"),
    }
    .into()
}

/// A part that refuses in its `install`, or in its `check` when `installs`.
struct Failing {
    installs: bool,
}

impl AppPart<()> for Failing {
    fn install(
        &self,
        _served: &Served,
        router: Router<()>,
        server: ServerConfig,
    ) -> Result<(Router<()>, ServerConfig), AnyError> {
        if self.installs {
            Ok((router, server))
        } else {
            Err(refusal())
        }
    }

    fn check(&self, _settings: &AppSettings) -> Result<(), AnyError> {
        Err(refusal())
    }
}

fn register_pages(router: Router<()>) -> Result<Router<()>, ServerError> {
    router.route(Route::html("/", |_: HttpContext<()>| async {
        Ok("<h1>Hi</h1>".to_owned())
    }))
}

/// The app `www`, its web listener on `port`.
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

#[tokio::test]
#[traced_test]
async fn a_part_whose_install_fails_stops_the_start_as_part_failed_and_is_logged_naming_it() {
    let app = App::new("www")
        .pages(register_pages)
        .state(|_| Ok(()))
        .part(Failing { installs: false });

    let error = app
        .serve_until(&settings(free_port()), pending::<()>())
        .await
        .expect_err("a part that cannot be installed stops the start");

    assert_eq!(cause_codes(&error), ["SERVE_017", "TEST_001"], "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
    assert!(!error.get().is_retryable());
    let Some(AppError::PartFailed { part, hook, .. }) = error.downcast_ref::<AppError>() else {
        panic!("expected PartFailed, got {error:?}");
    };
    assert!(part.ends_with("part_failures::Failing"), "{part}");
    assert_eq!(*hook, "install");
    logs_assert(|lines: &[&str]| {
        let stopped: Vec<_> = lines
            .iter()
            .filter(|line| line.contains("the app stopped"))
            .collect();
        match stopped.as_slice() {
            [line]
                if line.contains("SERVE_017")
                    && line.contains("part_failures::Failing")
                    && line.contains("relay.test refused the connection") =>
            {
                Ok(())
            }
            _ => Err(format!(
                "one stop line naming the part, its code and cause, got {stopped:?}"
            )),
        }
    });
}

#[test]
fn a_part_whose_check_fails_is_part_failed_naming_the_part_and_the_hook() {
    let error = App::new("www")
        .pages(register_pages)
        .state(|_| Ok(()))
        .part(Failing { installs: true })
        .check(&settings(free_port()))
        .expect_err("a part that refuses its check fails the check");

    assert_eq!(error.get().error_code(), "SERVE_017", "{error:?}");
    assert_eq!(error.get().http_status_code(), 500);
    assert!(!error.get().is_retryable());
    assert_eq!(cause_codes(&error), ["SERVE_017", "TEST_001"], "{error:?}");
    let Some(AppError::PartFailed { part, hook, .. }) = error.downcast_ref::<AppError>() else {
        panic!("expected PartFailed, got {error:?}");
    };
    assert!(part.ends_with("part_failures::Failing"), "{part}");
    assert_eq!(*hook, "check");
}
