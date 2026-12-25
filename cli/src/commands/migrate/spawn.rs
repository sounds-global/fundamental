//! Launches an app's `migrate` binary via `cargo run`, where its models and connections exist.

use std::process::{Command, ExitStatus};

use tracing::{debug, instrument};

use crate::helpers::{Project, resolve_app_bin, run_program, spawn_failure_as};
use crate::{CliError, CliResult, CommandContext};

const ROLE: &str = "migrate";

/// Runs `cargo run [-p <app>] --bin <bin> -- <words…>`, each word one argument, never through a shell.
///
/// Inside a project it runs `--app`, else the one app that has a migration binary; outside one,
/// the bare role. `fun migrate verify` runs it once per app.
///
/// # Errors
/// [`CliError::MigrateSpawn`], [`CliError::MigrateFailed`] or [`CliError::AppBinMissing`]; with no
/// `--app`, [`CliError::NoMigrator`] or [`CliError::AmbiguousMigrateApp`].
#[instrument(skip(ctx))]
pub(crate) fn run(
    app: Option<&str>,
    bin: Option<&str>,
    words: &[&str],
    ctx: &CommandContext,
) -> CliResult<()> {
    let heading = format!("Migrate ({})", words.first().copied().unwrap_or_default());
    let status = spawn(app, bin, &heading, words, ctx)?;
    if !status.success() {
        return Err(CliError::MigrateFailed {
            code: status.code().unwrap_or(1),
        });
    }
    Ok(())
}

/// Runs the binary as [`run`] does, under `heading`, and gives its exit status for the caller
/// to read: `fun keys stale` and `reseal` tell a finding (`3`) from a failure.
///
/// # Errors
/// As [`run`], but for [`CliError::MigrateFailed`]: an exit status is no error here.
#[instrument(skip(ctx))]
pub(crate) fn spawn(
    app: Option<&str>,
    bin: Option<&str>,
    heading: &str,
    words: &[&str],
    ctx: &CommandContext,
) -> CliResult<ExitStatus> {
    let discovered = found(Project::discover());
    let project = discovered.as_ref();
    let package = resolve_package(app, project)?;
    let bin = resolve_bin(bin, package.as_deref(), project)?;

    let mut cargo_args = vec!["run".to_string()];
    if let Some(package) = &package {
        cargo_args.push("-p".to_string());
        cargo_args.push(package.clone());
    }
    cargo_args.push("--bin".to_string());
    cargo_args.push(bin.clone());
    cargo_args.push("--".to_string());
    cargo_args.extend(words.iter().map(|word| (*word).to_string()));

    let ui = ctx.ui();
    ui.section(heading);
    ui.detail(format!("cargo {}", cargo_args.join(" ")));

    run_program("cargo", Command::new("cargo").args(&cargo_args)).map_err(|error| {
        spawn_failure_as(error, |source| CliError::MigrateSpawn {
            bin: bin.clone(),
            source,
        })
    })
}

/// The project `discovered` found, or `None` outside one, which runs the bare role; which way it
/// went is logged.
fn found(discovered: CliResult<Project>) -> Option<Project> {
    discovered
        .inspect_err(|error| debug!(?error, "outside a project: running the bare migrate role"))
        .ok()
}

/// `--app`, else inside a project the one app that has a migration binary, else `None` outside
/// one.
///
/// # Errors
/// [`CliError::NoMigrator`] when no app of the project has one, [`CliError::AmbiguousMigrateApp`]
/// when several do.
fn resolve_package(app: Option<&str>, project: Option<&Project>) -> CliResult<Option<String>> {
    if let Some(app) = app {
        return Ok(Some(app.to_string()));
    }
    let Some(project) = project else {
        return Ok(None);
    };
    let mut apps = project.apps_with_migrator();
    match apps.len() {
        0 => Err(CliError::NoMigrator),
        1 => Ok(Some(apps.remove(0))),
        _ => Err(CliError::AmbiguousMigrateApp {
            apps: apps.join(", "),
        }),
    }
}

/// `--bin`, else the app's manifest; outside a project, the bare role.
fn resolve_bin(
    bin: Option<&str>,
    package: Option<&str>,
    project: Option<&Project>,
) -> CliResult<String> {
    if let Some(bin) = bin {
        return Ok(bin.to_string());
    }
    match (project, package) {
        (Some(project), Some(package)) => resolve_app_bin(project, package, ROLE),
        _ => Ok(ROLE.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::logged;
    use std::fs;
    use tempfile::TempDir;

    fn project_with(app: &str, bins: &[&str]) -> (TempDir, Project) {
        let tmp = TempDir::new().expect("tempdir");
        fs::write(tmp.path().join("fun.toml"), "[project]\nname = \"p\"\n").expect("manifest");
        let app_dir = tmp.path().join("apps").join(app);
        fs::create_dir_all(&app_dir).expect("app dir");
        let body: String = bins
            .iter()
            .map(|b| format!("[[bin]]\nname = \"{b}\"\n\n"))
            .collect();
        fs::write(app_dir.join("Cargo.toml"), body).expect("crate manifest");
        let project = Project::discover_from(tmp.path()).expect("discoverable");
        (tmp, project)
    }

    #[test]
    fn an_explicit_bin_wins_over_the_convention() {
        let (_t, project) = project_with("layer0", &["layer0-migrate"]);
        let bin = resolve_bin(Some("ops"), Some("layer0"), Some(&project)).expect("explicit");
        assert_eq!(bin, "ops");
    }

    #[test]
    fn the_convention_resolves_the_prefixed_binary() {
        let (_t, project) = project_with("layer0", &["layer0", "layer0-migrate"]);
        let bin = resolve_bin(None, Some("layer0"), Some(&project)).expect("resolved");
        assert_eq!(bin, "layer0-migrate");
    }

    #[test]
    fn outside_a_project_the_bare_role_stands() {
        let bin = resolve_bin(None, None, None).expect("bare role");
        assert_eq!(bin, "migrate");
    }

    #[test]
    fn an_app_without_a_migration_binary_is_an_error() {
        use fundamental::core::Error as _;
        let (_t, project) = project_with("layer0", &["layer0"]);
        let err = resolve_bin(None, Some("layer0"), Some(&project)).expect_err("no migrator");
        assert_eq!(err.error_code(), "CLI_041");
    }

    /// One more app of `project`, with these `[[bin]]`s.
    fn add_app(project: &Project, app: &str, bins: &[&str]) {
        let app_dir = project.app_dir(app);
        fs::create_dir_all(&app_dir).expect("app dir");
        let body: String = bins
            .iter()
            .map(|b| format!("[[bin]]\nname = \"{b}\"\n\n"))
            .collect();
        fs::write(app_dir.join("Cargo.toml"), body).expect("crate manifest");
    }

    #[test]
    fn an_explicit_app_selects_the_package() {
        let (_t, project) = project_with("layer0", &["layer0-migrate"]);
        assert_eq!(
            resolve_package(Some("ops"), Some(&project)).expect("named"),
            Some("ops".to_string())
        );
        assert_eq!(resolve_package(None, None).expect("outside"), None);
    }

    #[test]
    fn without_an_app_the_one_with_a_migration_binary_is_run() {
        let (_t, project) = project_with("worker", &["worker"]);
        add_app(&project, "ops", &["ops"]);
        let bin = project.app_dir("worker").join("src").join("bin");
        fs::create_dir_all(&bin).expect("bin dir");
        fs::write(bin.join("migrate.rs"), "fn main() {}\n").expect("source");

        let package = resolve_package(None, Some(&project)).expect("the one migrator");
        assert_eq!(package.as_deref(), Some("worker"));
        assert_eq!(
            resolve_bin(None, package.as_deref(), Some(&project)).expect("found by cargo"),
            "migrate"
        );
    }

    #[test]
    fn without_an_app_several_migration_binaries_are_refused_by_name() {
        use fundamental::core::Error as _;
        let (_t, project) = project_with("worker", &["migrate"]);
        add_app(&project, "billing", &["billing-migrate"]);

        let err = resolve_package(None, Some(&project)).expect_err("two migrators");
        assert_eq!(err.error_code(), "CLI_111");
        assert!(
            matches!(&err, CliError::AmbiguousMigrateApp { apps } if apps == "billing, worker"),
            "{err:?}"
        );
        assert!(err.to_string().contains("--app <name>"), "{err}");
    }

    #[test]
    fn without_an_app_a_project_with_no_migration_binary_is_refused() {
        use fundamental::core::Error as _;
        let (_t, project) = project_with("ops", &["ops"]);
        let err = resolve_package(None, Some(&project)).expect_err("no migrator");
        assert_eq!(err.error_code(), "CLI_080");
    }

    #[test]
    fn outside_a_project_the_bare_role_is_run_and_the_fallback_is_logged() {
        let missing = CliError::NotInProject {
            start: "/nowhere".to_owned(),
        };
        let (project, logs) = logged(|| found(Err(missing)));
        assert!(project.is_none());
        assert!(
            logs.contains("DEBUG") && logs.contains("running the bare migrate role"),
            "{logs}"
        );
        assert!(logs.contains("NotInProject"), "{logs}");
    }

    #[test]
    fn inside_a_project_it_is_used_and_no_fallback_is_logged() {
        let (_t, project) = project_with("layer0", &["layer0-migrate"]);
        let (found_project, logs) = logged(|| found(Ok(project)));
        assert!(found_project.is_some());
        assert!(!logs.contains("bare migrate role"), "{logs}");
    }
}
