//! [`record_names`]: what `fun dev` and `fun build` do to an app's `names.lock` before each
//! build of it.

use tracing::{instrument, warn};

use super::{MountedNames, NamesFile, Project, StoredName};
use crate::CliResult;
use crate::ui::Ui;

/// Adds the stored names `app` mounts to its `names.lock`, writing the file when the app has
/// none, and says which were new. Nothing is removed from it, and a file that already holds
/// every name is left untouched. An app with no directory of its own is passed over.
///
/// A mounted marker whose name cannot be told from the sources is left out with a warning, so
/// the build goes on; `fun names check` is what refuses it.
///
/// # Errors
/// [`CliError::FileIo`](crate::CliError::FileIo) when a source or the file cannot be read or
/// written, [`CliError::TomlSyntax`](crate::CliError::TomlSyntax) when the app's `Cargo.toml`
/// is not valid TOML, and [`CliError::NamesFileShape`](crate::CliError::NamesFileShape) when a
/// line of the file is not `<kind> <name>`.
#[instrument(skip(project, ui), fields(root = %project.root().display()))]
pub(crate) fn record_names(project: &Project, app: &str, ui: &Ui) -> CliResult<()> {
    let Some(app_dir) = project.own_app_dir(app) else {
        return Ok(());
    };
    let mounted = MountedNames::of_app(project, app)?;
    say_unknown(app, &mounted, ui);
    let file = NamesFile::of_app(&app_dir)?;
    say_recorded(app, &file.record(mounted.names())?, ui);
    Ok(())
}

/// Says which names were `added` to the file of `app`, when any was.
fn say_recorded(app: &str, added: &[StoredName], ui: &Ui) {
    if added.is_empty() {
        return;
    }
    let listed: Vec<String> = added.iter().map(StoredName::to_string).collect();
    ui.detail(format!(
        "recorded in apps/{app}/{}: {}",
        NamesFile::NAME,
        listed.join(", ")
    ));
}

/// Says which mounts of `app` are left out of its file, and why.
fn say_unknown(app: &str, mounted: &MountedNames, ui: &Ui) {
    for unknown in mounted.unknown() {
        warn!(
            app,
            kind = %unknown.kind(),
            why = %unknown,
            "a mount's stored name could not be told; it is not recorded"
        );
        ui.note(format!("{}: not recorded, {unknown}", NamesFile::NAME));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::ShopProject;

    const ONE_JOB: &str =
        "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n";
    const NAMES: &str = "apps/www/names.lock";

    /// The shop project, whose app `www` has the library `lib`, once its names were recorded.
    fn recorded(lib: &str) -> ShopProject {
        let shop = ShopProject::new();
        shop.put("apps/www/src/lib.rs", lib);
        record_names(shop.project(), "www", &Ui::new(true)).expect("recorded");
        shop
    }

    #[test]
    fn the_names_an_app_mounts_are_recorded_in_a_new_file() {
        let shop = recorded(ONE_JOB);
        assert_eq!(
            shop.read(NAMES),
            format!("{}job lapse_hold\n", NamesFile::HEADER)
        );
    }

    #[test]
    fn a_name_mounted_later_is_added_after_those_recorded() {
        let shop = recorded(ONE_JOB);
        shop.put(
            "apps/www/src/lib.rs",
            "fundamental::mount_jobs! { SendReminder }\n#[job]\nasync fn send_reminder() {}\n",
        );
        record_names(shop.project(), "www", &Ui::new(true)).expect("recorded");
        assert_eq!(
            shop.read(NAMES),
            format!("{}job lapse_hold\njob send_reminder\n", NamesFile::HEADER)
        );
    }

    #[test]
    fn a_marker_whose_name_cannot_be_told_is_left_out_of_the_names_recorded() {
        let shop = recorded(
            "fundamental::mount_jobs! { LapseHold, elsewhere::Unseen }\n\
             #[job]\nasync fn lapse_hold() {}\n",
        );
        assert_eq!(
            shop.read(NAMES),
            format!("{}job lapse_hold\n", NamesFile::HEADER)
        );
    }

    #[test]
    fn an_app_without_a_crate_of_its_own_gets_no_file() {
        let shop = ShopProject::new();
        record_names(shop.project(), "www-eu", &Ui::new(true)).expect("nothing to do");
        assert!(!shop.path("apps/www-eu").exists());
    }
}
