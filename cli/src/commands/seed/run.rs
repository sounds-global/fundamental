//! `fun seed`: gate the environment, then launch the seeder via `cargo run [-p <app>] --bin <name>`.

use std::process::Command;

use fundamental::config::{AppSettings, ResolvedEnvironment};
use fundamental::core::BuildProfile;
use fundamental::core::env::EnvVars;
use fundamental::seed::{RELEASE_OVERRIDE_VAR, SeedError, guard_environment};
use tracing::{debug, instrument};

use super::SeedArgs;
use crate::helpers::{Project, run_program, spawn_failure_as};
use crate::{CliError, CliResult, CommandContext};

/// Gate the environment `vars` names, resolve the app whose seeds to run in the project
/// `discover` finds, and launch its seeder.
///
/// # Errors
/// [`SeedError`] when the environment cannot be resolved or may not be seeded,
/// [`CliError::AmbiguousSeedApp`] when several apps define seeds and no `--app` was given,
/// [`CliError::SeedSpawn`] when `cargo` cannot be launched, and [`CliError::SeedFailed`] when
/// the seeder exits unsuccessfully.
#[instrument(
    skip_all,
    fields(app = ?args.app, bin = %args.bin, release = args.release)
)]
pub(crate) fn run(
    args: SeedArgs,
    vars: &EnvVars,
    discover: impl FnOnce() -> CliResult<Project>,
    ctx: CommandContext,
) -> CliResult<()> {
    // A fast pre-check before any compile; the seeder re-checks in-process with the same resolver.
    let environment =
        ResolvedEnvironment::for_manifest(vars, AppSettings::MANIFEST, BuildProfile::Debug)
            .map_err(SeedError::from)?;
    guard_environment(&environment, args.release)?;

    let package = resolve_package(args.app.as_deref(), discover)?;
    let cargo_args = cargo_args(package.as_deref(), &args.bin);

    let ui = ctx.ui();
    ui.section(format!("Seeding ({})", environment.name()));
    ui.detail(format!("cargo {}", cargo_args.join(" ")));

    let status = run_program(
        "cargo",
        Command::new("cargo")
            .args(&cargo_args)
            .env(RELEASE_OVERRIDE_VAR, override_value(args.release)),
    )
    .map_err(|error| {
        spawn_failure_as(error, |source| CliError::SeedSpawn {
            bin: args.bin.clone(),
            source,
        })
    })?;

    if !status.success() {
        return Err(CliError::SeedFailed {
            code: status.code().unwrap_or(1),
        });
    }

    Ok(())
}

/// The app owning the seeds: `--app`, the sole app with `seeds/` in the project `discover`
/// finds, or `None` for a package-less run outside one, which is logged.
///
/// # Errors
/// [`CliError::AmbiguousSeedApp`] when several apps define seeds and no `--app` was given.
fn resolve_package(
    app: Option<&str>,
    discover: impl FnOnce() -> CliResult<Project>,
) -> Result<Option<String>, CliError> {
    if let Some(app) = app {
        return Ok(Some(app.to_string()));
    }
    let project = match discover() {
        Ok(project) => project,
        Err(error) => {
            debug!(?error, "outside a project: seeding with no package");
            return Ok(None);
        }
    };
    let mut apps = project.apps_with_seeds();
    match apps.len() {
        0 => Ok(None),
        1 => Ok(Some(apps.remove(0))),
        _ => Err(CliError::AmbiguousSeedApp {
            apps: apps.join(", "),
        }),
    }
}

fn cargo_args(package: Option<&str>, bin: &str) -> Vec<String> {
    let mut args = vec!["run".to_string()];
    if let Some(package) = package {
        args.push("-p".to_string());
        args.push(package.to_string());
    }
    args.push("--bin".to_string());
    args.push(bin.to_string());
    args
}

/// Set explicitly either way, so an inherited value cannot re-enable the override.
fn override_value(release: bool) -> &'static str {
    if release { "1" } else { "0" }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental::core::Environment;
    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::{assert_span, logged};

    fn project_seeding(apps: &[&str]) -> (TempDir, Project) {
        let tmp = TempDir::new().expect("tempdir");
        fs::write(tmp.path().join("fun.toml"), "[project]\nname = \"p\"\n").expect("manifest");
        for app in apps {
            fs::create_dir_all(tmp.path().join("apps").join(app).join("seeds")).expect("seeds");
        }
        let project = Project::discover_from(tmp.path()).expect("discoverable");
        (tmp, project)
    }

    fn outside() -> CliResult<Project> {
        Err(CliError::NotInProject {
            start: "/nowhere".to_owned(),
        })
    }

    #[test]
    fn outside_a_project_seeds_with_no_package_and_logs_the_fallback() {
        let (package, logs) = logged(|| resolve_package(None, outside));
        assert_eq!(package.expect("no package"), None);
        assert!(
            logs.contains("DEBUG") && logs.contains("outside a project: seeding with no package"),
            "{logs}"
        );
        assert!(logs.contains("NotInProject"), "{logs}");
    }

    #[test]
    fn a_named_app_is_seeded_without_looking_for_a_project() {
        let (package, logs) = logged(|| {
            resolve_package(Some("billing"), || -> CliResult<Project> {
                panic!("no project is looked for when an app is named")
            })
        });
        assert_eq!(package.expect("named"), Some("billing".to_owned()));
        assert!(!logs.contains("outside a project"), "{logs}");
    }

    #[test]
    fn the_sole_app_with_seeds_is_seeded() {
        let (_tmp, project) = project_seeding(&["main"]);
        let package = resolve_package(None, || Ok(project)).expect("one app");
        assert_eq!(package, Some("main".to_owned()));
    }

    #[test]
    fn several_apps_with_seeds_and_no_app_named_are_refused() {
        let (_tmp, project) = project_seeding(&["main", "ops"]);
        let error = resolve_package(None, || Ok(project)).expect_err("ambiguous");
        assert!(
            matches!(error, CliError::AmbiguousSeedApp { .. }),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_014");
        assert_eq!(error.http_status_code(), 400);
    }

    fn args(app: Option<&str>) -> SeedArgs {
        SeedArgs {
            bin: "seed".to_owned(),
            app: app.map(str::to_owned),
            release: false,
        }
    }

    /// The `run` span opened, and no error logged: the dispatch in `Cli::run` logs it.
    fn assert_run_span_opened_and_nothing_logged_as_an_error(logs: &str, field: (&str, &str)) {
        let opened = logs
            .lines()
            .find(|line| line.contains(" run{") && line.ends_with("fun::commands::seed::run: new"))
            .unwrap_or_else(|| panic!("no run span: {logs}"));
        assert_span(opened, "run", &[field]);
        assert!(!logs.contains(" ERROR "), "{logs}");
    }

    #[test]
    fn a_deployed_environment_is_refused_under_the_commands_span_and_left_to_the_dispatch_to_log() {
        let production = EnvVars::fixed([(Environment::ENV_VAR, "production")]);
        let (answer, logs) = logged(|| {
            run(
                args(None),
                &production,
                || -> CliResult<Project> { panic!("no project is looked for once refused") },
                CommandContext::new(true),
            )
        });
        let error = answer.expect_err("production is refused");
        assert!(
            matches!(
                error,
                CliError::Seed(SeedError::EnvironmentNotAllowed { .. })
            ),
            "{error:?}"
        );
        assert_run_span_opened_and_nothing_logged_as_an_error(&logs, ("release", "false"));
    }

    #[test]
    fn an_ambiguous_app_is_refused_under_the_commands_span_and_left_to_the_dispatch_to_log() {
        let (_tmp, project) = project_seeding(&["main", "ops"]);
        let (answer, logs) = logged(|| {
            run(
                args(None),
                &EnvVars::none(),
                || Ok(project),
                CommandContext::new(true),
            )
        });
        let error = answer.expect_err("ambiguous");
        assert!(
            matches!(error, CliError::AmbiguousSeedApp { .. }),
            "{error:?}"
        );
        assert_run_span_opened_and_nothing_logged_as_an_error(&logs, ("bin", "seed"));
    }

    #[test]
    fn override_value_reflects_the_flag() {
        assert_eq!(override_value(true), "1");
        assert_eq!(override_value(false), "0");
    }

    #[test]
    fn cargo_args_without_a_package_omit_dash_p() {
        assert_eq!(cargo_args(None, "seed"), vec!["run", "--bin", "seed"]);
    }

    #[test]
    fn cargo_args_with_a_package_target_it() {
        assert_eq!(
            cargo_args(Some("main"), "seed"),
            vec!["run", "-p", "main", "--bin", "seed"]
        );
    }
}
