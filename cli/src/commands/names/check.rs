//! `fun names check`: every app's `names.lock` holds each stored name the app mounts.

use tracing::instrument;

use super::{NamesArgs, NamesCommand};
use crate::helpers::{Manifest, MountedNames, NamesFile, Project};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext};

/// Checks the names file of every app with a crate of its own, or of the one named.
///
/// It writes nothing: `fun dev` and `fun build` record. It is the gate that keeps a stale
/// `names.lock` from merging, since a name that was never recorded is one the build cannot
/// miss later.
///
/// # Errors
/// [`CliError::MountedNamesUnknown`] when a mounted marker's name cannot be told from the
/// sources, [`CliError::NamesFileStale`] when a mounted name is not recorded, and what
/// reading the project, its sources or a names file refuses.
#[instrument(skip(ctx))]
pub(crate) fn run(args: NamesArgs, ctx: CommandContext) -> CliResult<()> {
    let NamesCommand::Check { app } = args.command;
    let project = Project::discover()?;
    let manifest = Manifest::load(&project.manifest_path())?;
    let apps = match app {
        Some(app) => vec![manifest.resolve_app(Some(app))?],
        None => manifest.app_names(),
    };
    check(&project, &apps, ctx.ui())
}

/// Checks each of `apps` that has a crate of its own; an instance of another app has none.
fn check(project: &Project, apps: &[String], ui: &Ui) -> CliResult<()> {
    ui.section("Names (check)");
    let (mut unrecorded, mut unknown) = (0_usize, 0_usize);
    for app in apps {
        let app_dir = project.app_dir(app);
        if !app_dir.is_dir() {
            continue;
        }
        let mounted = MountedNames::of_app(project, app)?;
        let missing = NamesFile::of_app(&app_dir)?.missing(mounted.names());
        if missing.is_empty() && mounted.unknown().is_empty() {
            ui.detail(format!("{app}: {}", ui.ok("recorded")));
            continue;
        }
        let behind = missing.len().saturating_add(mounted.unknown().len());
        ui.detail(format!("{app}: {}", ui.warn(&behind.to_string())));
        for name in &missing {
            ui.note(format!("{name} is not in apps/{app}/{}", NamesFile::NAME));
        }
        for marker in mounted.unknown() {
            ui.note(marker);
        }
        unrecorded = unrecorded.saturating_add(missing.len());
        unknown = unknown.saturating_add(mounted.unknown().len());
    }
    if unknown > 0 {
        return Err(CliError::MountedNamesUnknown { count: unknown });
    }
    if unrecorded > 0 {
        return Err(CliError::NamesFileStale { count: unrecorded });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental::Error as _;
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::record_names;

    /// A project with the app `www`, whose library is `lib`.
    fn project(lib: &str) -> (TempDir, Project) {
        let tmp = TempDir::new().expect("tempdir");
        fs::write(tmp.path().join("fun.toml"), "[project]\nname = \"shop\"\n").expect("manifest");
        let app = tmp.path().join("apps").join("www");
        fs::create_dir_all(app.join("src")).expect("dirs");
        fs::write(app.join("Cargo.toml"), "[package]\nname = \"www\"\n").expect("crate manifest");
        fs::write(app.join("src").join("lib.rs"), lib).expect("lib");
        let project = Project::discover_from(tmp.path()).expect("discoverable");
        (tmp, project)
    }

    fn checked(project: &Project) -> CliResult<()> {
        check(project, &["www".to_owned()], &Ui::new(true))
    }

    const ONE_JOB: &str =
        "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n";

    #[test]
    fn an_app_whose_file_holds_every_mounted_name_passes() {
        let (_tmp, project) = project(ONE_JOB);
        record_names(&project, "www", &Ui::new(true)).expect("recorded");
        checked(&project).expect("nothing is behind");
    }

    #[test]
    fn an_app_that_mounts_nothing_passes_with_or_without_the_file() {
        let (_tmp, project) = project("fundamental::mount_slices! {}\n");
        checked(&project).expect("nothing to record");
        record_names(&project, "www", &Ui::new(true)).expect("recorded");
        checked(&project).expect("nothing to record");
    }

    #[test]
    fn a_mounted_name_the_file_does_not_hold_is_refused_and_nothing_is_written() {
        let (_tmp, project) = project(ONE_JOB);
        let err = checked(&project).expect_err("the job was never recorded");
        assert_eq!(err.error_code(), "CLI_107");
        assert!(err.to_string().contains("1 mounted name(s)"), "{err}");
        assert!(!project.app_dir("www").join(NamesFile::NAME).exists());
    }

    #[test]
    fn a_name_mounted_after_the_file_was_written_is_refused() {
        let (_tmp, project) = project(ONE_JOB);
        record_names(&project, "www", &Ui::new(true)).expect("recorded");
        fs::write(
            project.app_dir("www").join("src").join("lib.rs"),
            "fundamental::mount_jobs! { LapseHold, SendReminder }\n\
             #[job]\nasync fn lapse_hold() {}\n#[job]\nasync fn send_reminder() {}\n",
        )
        .expect("lib");
        let err = checked(&project).expect_err("`send_reminder` is new");
        assert_eq!(err.error_code(), "CLI_107");
    }

    #[test]
    fn a_recorded_name_that_is_no_longer_mounted_is_the_builds_to_refuse() {
        let (_tmp, project) = project(ONE_JOB);
        record_names(&project, "www", &Ui::new(true)).expect("recorded");
        fs::write(
            project.app_dir("www").join("src").join("lib.rs"),
            "fundamental::mount_jobs! { retired = [\"lapse_hold\"] }\n",
        )
        .expect("lib");
        checked(&project).expect("every mounted name is recorded");
    }

    #[test]
    fn a_mounted_marker_whose_name_cannot_be_told_is_refused() {
        let (_tmp, project) = project("fundamental::mount_jobs! { elsewhere::Unseen }\n");
        let err = checked(&project).expect_err("`Unseen` is declared nowhere");
        assert_eq!(err.error_code(), "CLI_108");
    }

    #[test]
    fn an_app_without_a_crate_of_its_own_is_passed_over() {
        let (_tmp, project) = project(ONE_JOB);
        check(&project, &["www-eu".to_owned()], &Ui::new(true)).expect("an instance has no crate");
    }
}
