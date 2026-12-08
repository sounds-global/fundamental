//! [`record_names`]: what `fun dev` and `fun build` do to an app's `names.lock` before they
//! build it.

use tracing::{instrument, warn};

use super::{MountedNames, NamesFile, Project, StoredName};
use crate::CliResult;
use crate::ui::Ui;

/// Adds the stored names `app` mounts to its `names.lock`, writing the file when the app has
/// none, and says which were new. Nothing is removed from it.
///
/// A mounted marker whose name cannot be told from the sources is left out with a warning, so
/// the build goes on; `fun names check` is what refuses it.
///
/// # Errors
/// [`CliError::FileIo`](crate::CliError::FileIo) when a source or the file cannot be read or
/// written, [`CliError::NamesFileShape`](crate::CliError::NamesFileShape) when a line of the
/// file is not `<kind> <name>`.
#[instrument(skip(project, ui), fields(root = %project.root().display()))]
pub(crate) fn record_names(project: &Project, app: &str, ui: &Ui) -> CliResult<()> {
    let app_dir = project.app_dir(app);
    if !app_dir.is_dir() {
        return Ok(());
    }
    let mounted = MountedNames::of_app(project, app)?;
    say_unknown(app, &mounted, ui);
    let file = NamesFile::of_app(&app_dir)?;
    let added = file.record(mounted.names())?;
    if !added.is_empty() {
        let listed: Vec<String> = added.iter().map(StoredName::to_string).collect();
        ui.detail(format!(
            "recorded in apps/{app}/{}: {}",
            NamesFile::NAME,
            listed.join(", ")
        ));
    }
    Ok(())
}

/// Says which mounted markers of `app` are left out of its file, and why.
fn say_unknown(app: &str, mounted: &MountedNames, ui: &Ui) {
    for unknown in mounted.unknown() {
        warn!(app, marker = %unknown, "a mounted marker's stored name could not be told");
        ui.note(format!("{}: not recorded, {unknown}", NamesFile::NAME));
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn project(lib: &str) -> (TempDir, Project) {
        let tmp = TempDir::new().expect("tempdir");
        fs::write(tmp.path().join("fun.toml"), "[project]\nname = \"shop\"\n").expect("manifest");
        let src = tmp.path().join("apps").join("www").join("src");
        fs::create_dir_all(&src).expect("dirs");
        fs::write(
            tmp.path().join("apps").join("www").join("Cargo.toml"),
            "[package]\nname = \"www\"\n",
        )
        .expect("crate manifest");
        fs::write(src.join("lib.rs"), lib).expect("lib");
        let project = Project::discover_from(tmp.path()).expect("discoverable");
        (tmp, project)
    }

    fn names_lock(project: &Project) -> Option<String> {
        fs::read_to_string(project.app_dir("www").join(NamesFile::NAME)).ok()
    }

    #[test]
    fn the_names_an_app_mounts_are_recorded_and_a_later_one_is_added() {
        let (_tmp, project) =
            project("fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n");
        let ui = Ui::new(true);
        record_names(&project, "www", &ui).expect("recorded");
        assert_eq!(
            names_lock(&project),
            Some(format!("{}job lapse_hold\n", NamesFile::HEADER))
        );

        fs::write(
            project.app_dir("www").join("src").join("lib.rs"),
            "fundamental::mount_jobs! { SendReminder }\n#[job]\nasync fn send_reminder() {}\n",
        )
        .expect("lib");
        record_names(&project, "www", &ui).expect("recorded");
        assert_eq!(
            names_lock(&project),
            Some(format!(
                "{}job lapse_hold\njob send_reminder\n",
                NamesFile::HEADER
            ))
        );
    }

    #[test]
    fn a_marker_whose_name_cannot_be_told_is_left_out_and_the_rest_recorded() {
        let (_tmp, project) = project(
            "fundamental::mount_jobs! { LapseHold, elsewhere::Unseen }\n\
             #[job]\nasync fn lapse_hold() {}\n",
        );
        record_names(&project, "www", &Ui::new(true)).expect("recorded");
        assert_eq!(
            names_lock(&project),
            Some(format!("{}job lapse_hold\n", NamesFile::HEADER))
        );
    }

    #[test]
    fn an_app_without_a_crate_of_its_own_gets_no_file() {
        let (_tmp, project) = project("");
        record_names(&project, "www-eu", &Ui::new(true)).expect("nothing to do");
        assert!(!project.app_dir("www-eu").exists());
    }
}
