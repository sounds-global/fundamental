//! `fun migrate verify`: every app's migrations replayed from scratch and as the upgrade from the base.

use std::path::Path;

use tracing::field::Empty;
use tracing::{Span, error, info, instrument};

use super::MigrateVerifyArgs;
use super::revision::commit_of;
use super::spawn;
use crate::helpers::{Project, git};
use crate::{CliError, CliResult, CommandContext};

const MAIN: &str = "origin/main";

/// Runs every app's `migrate verify <sha>` against one resolved base, returning the first failure.
///
/// Its span records the app whose failure is returned as `failed_app`; the dispatch in
/// [`Cli::run`](crate::cli::Cli::run) logs that error.
///
/// # Errors
/// [`CliError::VerifyBaseUnresolved`], [`CliError::NoMigrator`], or the first failure
/// ([`CliError::MigrateFailed`]).
#[instrument(skip(ctx), fields(failed_app = Empty))]
#[expect(
    clippy::cognitive_complexity,
    reason = "straight-line; each tracing event's expansion is counted"
)]
pub(crate) fn run(args: MigrateVerifyArgs, ctx: CommandContext) -> CliResult<()> {
    let project = Project::discover()?;
    let base = resolve_base(project.root(), args.base.as_deref())?;
    let apps = apps_to_verify(&project, args.app)?;
    info!(base, apps = apps.len(), "verifying migrations");
    first_failure(&apps, |app| {
        spawn::run(Some(app), None, &["verify", &base], &ctx)
    })
}

/// Verifies every app with `verify`, returning the first failure and recording its app as the
/// current span's `failed_app`.
///
/// Every app is verified whatever the others answer. A failure after the first is not returned,
/// so it is logged here, at `error!` with its app, as the returned one is by the dispatch in
/// [`Cli::run`](crate::cli::Cli::run).
///
/// # Errors
/// The first app's failure.
fn first_failure(apps: &[String], mut verify: impl FnMut(&str) -> CliResult<()>) -> CliResult<()> {
    let mut first = None;
    for app in apps {
        let Err(failure) = verify(app) else {
            continue;
        };
        if first.is_none() {
            Span::current().record("failed_app", app.as_str());
            first = Some(failure);
        } else {
            error!(
                app = app.as_str(),
                error = ?failure,
                "this app's migrations failed verification too; the first app's failure is returned"
            );
        }
    }
    first.map_or(Ok(()), Err)
}

/// The app named, or every app with a migration binary.
///
/// # Errors
/// [`CliError::NoMigrator`] when none is named and no app has one.
fn apps_to_verify(project: &Project, app: Option<String>) -> CliResult<Vec<String>> {
    if let Some(app) = app {
        return Ok(vec![app]);
    }
    let apps = project.apps_with_migrator();
    if apps.is_empty() {
        return Err(CliError::NoMigrator);
    }
    Ok(apps)
}

/// The commit `base` names, or the merge base of `HEAD` and `origin/main`.
///
/// # Errors
/// [`CliError::VerifyBaseUnresolved`] when it names no commit of the repository at `root`.
fn resolve_base(root: &Path, base: Option<&str>) -> CliResult<String> {
    let unresolved = |base: &str, reason: &str| CliError::VerifyBaseUnresolved {
        base: base.to_owned(),
        reason: reason.to_owned(),
    };
    let named = match base {
        Some(base) => base.to_owned(),
        None => git(root, &["merge-base", "HEAD", MAIN]).map_err(|_| {
            unresolved(
                &format!("merge-base(HEAD, {MAIN})"),
                "this branch shares no commit with origin/main here; fetch it, or name one",
            )
        })?,
    };
    commit_of(root, &named).map_err(|reason| unresolved(&named, reason))
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use fundamental::core::Error as _;

    use tracing::field::Empty;
    use tracing::info_span;

    use super::{apps_to_verify, first_failure, resolve_base};
    use crate::CliError;
    use crate::helpers::{Project, logged};

    fn repository() -> (tempfile::TempDir, String) {
        let dir = tempfile::TempDir::new().expect("temp dir");
        std::fs::write(dir.path().join("fun.toml"), "[project]\nname = \"p\"\n").expect("file");
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["add", "."],
            &["commit", "-q", "-m", "first"],
        ] {
            let status = Command::new("git")
                .current_dir(dir.path())
                .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .status()
                .expect("git runs");
            assert!(status.success(), "git {args:?}");
        }
        let head = Command::new("git")
            .current_dir(dir.path())
            .args(["rev-parse", "HEAD"])
            .output()
            .expect("git runs");
        let head = String::from_utf8_lossy(&head.stdout).trim().to_owned();
        (dir, head)
    }

    #[test]
    fn a_named_base_is_resolved_to_its_commit_before_any_binary_runs() {
        let (dir, head) = repository();
        assert_eq!(resolve_base(dir.path(), Some("main")).expect("main"), head);
    }

    #[test]
    fn a_base_that_names_no_commit_is_refused_with_its_code() {
        let (dir, _) = repository();
        for base in ["no-such-branch", "--upload-pack=x", ""] {
            let error = resolve_base(dir.path(), Some(base)).expect_err(base);
            assert_eq!(error.error_code(), "CLI_079", "{base:?}");
        }
    }

    #[test]
    fn with_no_app_named_every_app_with_a_migrator_is_verified() {
        let (dir, _) = repository();
        for (app, bins) in [("ops", "[[bin]]\nname = \"ops-migrate\"\n"), ("www", "")] {
            let app_dir = dir.path().join("apps").join(app);
            std::fs::create_dir_all(&app_dir).expect("app dir");
            std::fs::write(app_dir.join("Cargo.toml"), bins).expect("manifest");
        }
        let project = Project::discover_from(dir.path()).expect("a project");
        assert_eq!(apps_to_verify(&project, None).expect("ops"), ["ops"]);
        assert_eq!(
            apps_to_verify(&project, Some("www".to_owned())).expect("named"),
            ["www"]
        );
    }

    #[test]
    fn with_no_migrator_there_is_nothing_to_verify() {
        let (dir, _) = repository();
        let project = Project::discover_from(dir.path()).expect("a project");
        let error = apps_to_verify(&project, None).expect_err("no app");
        assert_eq!(error.error_code(), "CLI_080");
    }

    #[test]
    fn with_no_origin_main_the_default_base_says_what_to_do() {
        let (dir, _) = repository();
        let error = resolve_base(dir.path(), None).expect_err("no origin here");
        assert_eq!(error.error_code(), "CLI_079");
        assert!(error.to_string().contains("--base"), "{error}");
    }

    fn apps(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn failing(app: &str) -> Result<(), CliError> {
        match app {
            "ops" => Err(CliError::MigrateFailed { code: 3 }),
            "www" => Err(CliError::MigrateFailed { code: 4 }),
            _ => Ok(()),
        }
    }

    #[test]
    fn every_app_is_verified_and_the_first_failure_is_returned() {
        let mut verified = Vec::new();
        let answer = first_failure(&apps(&["ops", "api", "www"]), |app| {
            verified.push(app.to_owned());
            failing(app)
        });
        assert_eq!(verified, ["ops", "api", "www"]);
        let error = answer.expect_err("ops fails");
        assert!(
            matches!(error, CliError::MigrateFailed { code: 3 }),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_018");
        assert_eq!(error.http_status_code(), 500);
    }

    #[test]
    fn a_later_failure_is_logged_as_an_error_naming_its_app() {
        let (answer, logs) = logged(|| {
            let _span = info_span!("run", failed_app = Empty).entered();
            first_failure(&apps(&["ops", "api", "www"]), failing)
        });
        assert!(answer.is_err());
        let errors: Vec<&str> = logs.lines().filter(|line| line.contains("ERROR")).collect();
        assert_eq!(errors.len(), 1, "{logs}");
        assert!(errors[0].contains("app=\"www\""), "{logs}");
        assert!(errors[0].contains("code: 4"), "{logs}");
        assert!(logs.contains("failed_app=\"ops\""), "{logs}");
    }

    #[test]
    fn with_every_app_verified_nothing_is_logged_or_recorded() {
        let (answer, logs) = logged(|| {
            let _span = info_span!("run", failed_app = Empty).entered();
            first_failure(&apps(&["api"]), failing)
        });
        assert!(answer.is_ok());
        assert!(!logs.contains("ERROR"), "{logs}");
        assert!(!logs.contains("failed_app="), "{logs}");
    }
}
