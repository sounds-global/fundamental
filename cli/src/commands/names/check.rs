//! `fun names check`: every app's `names.lock` holds each stored name the app mounts.

use tracing::{debug, instrument};

use super::{NamesArgs, NamesCommand};
use crate::helpers::{Manifest, MountedNames, NamesFile, Project, StoredName, UnknownMount};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext};

/// Checks the names file of every app with a crate of its own, or of the one named. An
/// instance of another app is checked as the app it is built from.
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
    let named = match app {
        Some(app) => vec![manifest.resolve_app(Some(app))?],
        None => manifest.app_names(),
    };
    check(&project, &manifest.built_from(&named), ctx.ui())
}

/// What an app's names file is behind by.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Behind {
    /// The mounted names the file does not hold.
    unrecorded: usize,
    /// The mounts whose names could not be told.
    unknown: usize,
}

/// Checks each of `apps`.
#[instrument(skip(project, ui), fields(root = %project.root().display()))]
fn check(project: &Project, apps: &[String], ui: &Ui) -> CliResult<()> {
    ui.section("Names (check)");
    let mut total = Behind::default();
    for app in apps {
        let behind = check_app(project, app, ui)?;
        total.unrecorded = total.unrecorded.saturating_add(behind.unrecorded);
        total.unknown = total.unknown.saturating_add(behind.unknown);
    }
    if total.unknown > 0 {
        return Err(CliError::MountedNamesUnknown {
            count: total.unknown,
        });
    }
    if total.unrecorded > 0 {
        return Err(CliError::NamesFileStale {
            count: total.unrecorded,
        });
    }
    Ok(())
}

/// Checks the names file of `app` and says what it is behind by; an app with no directory of
/// its own is passed over.
#[instrument(skip(project, ui), fields(root = %project.root().display()))]
fn check_app(project: &Project, app: &str, ui: &Ui) -> CliResult<Behind> {
    let Some(app_dir) = project.own_app_dir(app) else {
        return Ok(Behind::default());
    };
    let mounted = MountedNames::of_app(project, app)?;
    let missing = NamesFile::of_app(&app_dir)?.missing(mounted.names());
    let behind = Behind {
        unrecorded: missing.len(),
        unknown: mounted.unknown().len(),
    };
    if behind == Behind::default() {
        ui.detail(format!("{app}: {}", ui.ok("recorded")));
    } else {
        say_behind(app, &missing, mounted.unknown(), ui);
    }
    Ok(behind)
}

/// Says what the names file of `app` is behind by: each name it does not hold, and each mount
/// whose name could not be told.
fn say_behind(app: &str, missing: &[StoredName], unknown: &[UnknownMount], ui: &Ui) {
    let count = missing.len().saturating_add(unknown.len());
    ui.detail(format!("{app}: {}", ui.warn(&count.to_string())));
    for name in missing {
        ui.note(format!("{name} is not in apps/{app}/{}", NamesFile::NAME));
    }
    for mount in unknown {
        ui.note(mount.to_string());
    }
    debug!(
        unrecorded = missing.len(),
        unknown = unknown.len(),
        "the app's names file is behind"
    );
}

#[cfg(test)]
mod tests {
    use fundamental::Error as _;

    use super::*;
    use crate::helpers::{ShopProject, record_names};

    /// The shop project, whose app `www` has the library `lib`.
    fn shop(lib: &str) -> ShopProject {
        let shop = ShopProject::new();
        shop.put("apps/www/src/lib.rs", lib);
        shop
    }

    fn record(shop: &ShopProject) {
        record_names(shop.project(), "www", &Ui::new(true)).expect("recorded");
    }

    fn checked(shop: &ShopProject) -> CliResult<()> {
        check(shop.project(), &["www".to_owned()], &Ui::new(true))
    }

    const ONE_JOB: &str =
        "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n";

    #[test]
    fn an_app_whose_file_holds_every_mounted_name_passes() {
        let shop = shop(ONE_JOB);
        record(&shop);
        checked(&shop).expect("nothing is behind");
    }

    #[test]
    fn an_app_that_mounts_nothing_passes_without_the_file() {
        let shop = shop("fundamental::mount_slices! {}\n");
        checked(&shop).expect("nothing to record");
    }

    #[test]
    fn an_app_that_mounts_nothing_passes_with_the_file() {
        let shop = shop("fundamental::mount_slices! {}\n");
        record(&shop);
        checked(&shop).expect("nothing to record");
    }

    #[test]
    fn a_mounted_name_the_file_does_not_hold_is_refused_with_the_count() {
        let shop = shop(ONE_JOB);
        let err = checked(&shop).expect_err("the job was never recorded");
        assert_eq!(
            (
                err.error_code(),
                err.to_string().contains("1 mounted name(s)")
            ),
            ("CLI_107", true),
            "{err}"
        );
    }

    #[test]
    fn the_check_writes_nothing() {
        let shop = shop(ONE_JOB);
        checked(&shop).expect_err("the job was never recorded");
        assert!(!shop.path("apps/www/names.lock").exists());
    }

    #[test]
    fn a_name_mounted_after_the_file_was_written_is_refused() {
        let shop = shop(ONE_JOB);
        record(&shop);
        shop.put(
            "apps/www/src/lib.rs",
            "fundamental::mount_jobs! { LapseHold, SendReminder }\n\
             #[job]\nasync fn lapse_hold() {}\n#[job]\nasync fn send_reminder() {}\n",
        );
        let err = checked(&shop).expect_err("`send_reminder` is new");
        assert_eq!(err.error_code(), "CLI_107");
    }

    #[test]
    fn a_recorded_name_that_is_no_longer_mounted_is_the_builds_to_refuse() {
        let shop = shop(ONE_JOB);
        record(&shop);
        shop.put(
            "apps/www/src/lib.rs",
            "fundamental::mount_jobs! { retired = [\"lapse_hold\"] }\n",
        );
        checked(&shop).expect("every mounted name is recorded");
    }

    #[test]
    fn a_mounted_marker_whose_name_cannot_be_told_is_refused() {
        let shop = shop("fundamental::mount_jobs! { elsewhere::Unseen }\n");
        let err = checked(&shop).expect_err("`Unseen` is declared nowhere");
        assert_eq!(err.error_code(), "CLI_108");
    }

    #[test]
    fn a_mount_list_that_cannot_be_read_is_refused() {
        let shop = shop(
            "fundamental::mount_jobs! { LapseHold, gone = [\"send_reminder\"] }\n\
             #[job]\nasync fn lapse_hold() {}\n",
        );
        record(&shop);
        let err = checked(&shop).expect_err("the list is not markers and retired names");
        assert_eq!(err.error_code(), "CLI_108");
    }

    #[test]
    fn a_refused_check_opens_its_span_with_the_root_and_leaves_the_refusal_unlogged() {
        let shop = shop(ONE_JOB);
        let (refused, logs) = crate::helpers::logged(|| checked(&shop));
        refused.expect_err("the job was never recorded");
        let opened = logs
            .lines()
            .find(|line| line.contains(" check{") && line.ends_with(": new"))
            .unwrap_or_else(|| panic!("no check span: {logs}"));
        crate::helpers::assert_span(
            opened,
            "check",
            &[("root", &shop.project().root().display().to_string())],
        );
        assert!(!logs.contains(" ERROR "), "{logs}");
    }

    #[test]
    fn an_app_without_a_crate_of_its_own_is_passed_over() {
        let shop = shop(ONE_JOB);
        check(shop.project(), &["www-eu".to_owned()], &Ui::new(true))
            .expect("an instance has no crate");
    }
}
