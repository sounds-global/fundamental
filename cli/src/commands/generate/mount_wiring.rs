//! [`MountWiring`]: the apps a generator adds its new item to, and the edit of their mount lists.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use console::user_attended;
use tracing::{debug, info, instrument, warn};

use super::{MountInsert, MountList, MountedItem};
use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};
use crate::helpers::{
    CrateManifest, DomainCargoFeature, DomainCrate, DomainModule, Manifest, Project, ServingApps,
    write_file,
};
use crate::ui::Ui;
use crate::{CliError, CliResult};

/// How many directories the native crate, `apps/<app>/native/`, lies below the workspace root.
const NATIVE_DEPTH: usize = 3;

/// Why a file that declares no such mount list, or does not exist, is left as it is.
const NO_SUCH_LIST: &str = "it declares no such list";

/// The apps chosen to serve a generated item, each with the mount lists it names it in.
///
/// Resolved before the generator writes anything, so a refused `--app` leaves the project as it
/// was; applied once the item exists.
#[derive(Debug)]
pub(crate) struct MountWiring {
    item: MountedItem,
    domain: DomainCrate,
    apps: Vec<(String, Vec<MountList>)>,
}

impl MountWiring {
    /// The apps that serve `item`, generated into `domain`: `flag`, else a multi-select at a
    /// terminal of the apps that depend on the domain and have a surface that serves the item,
    /// else none.
    ///
    /// # Errors
    /// [`CliError::AppNotFound`] for an app in `flag` that `fun.toml` does not declare,
    /// [`CliError::AppWithoutDomain`] for one that does not depend on `domain`,
    /// [`CliError::Io`] or [`CliError::TomlParse`] for one whose `Cargo.toml` cannot be read,
    /// [`CliError::PromptFailed`], or a `fun.toml` that cannot be read.
    #[instrument(
        skip(prompts, project, domain, item),
        fields(package = domain.package(), item = item.path()),
        err(Debug)
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn resolve(
        prompts: &ScaffoldPrompts,
        project: &Project,
        domain: &DomainCrate,
        item: MountedItem,
        flag: Option<&[String]>,
    ) -> CliResult<Self> {
        let kind = item.kind();
        let manifest = Manifest::load(&project.manifest_path())?;
        let serving = ServingApps::read(project, &manifest.app_names(), domain, |app| {
            !kind.lists(&manifest, app).is_empty()
        });
        let chosen =
            PlanResolver::new(prompts, user_attended()).serving_apps(kind.noun(), flag, serving)?;
        let apps = chosen
            .into_iter()
            .map(|app| {
                let lists = kind.lists(&manifest, &app);
                (app, lists)
            })
            .collect();
        Ok(Self {
            item,
            domain: domain.clone(),
            apps,
        })
    }

    /// The chosen apps that have a surface serving the item, so that a mount list of theirs
    /// names it, in the order chosen.
    pub(crate) fn serving_apps(&self) -> impl Iterator<Item = &str> {
        self.apps
            .iter()
            .filter(|(_, lists)| !lists.is_empty())
            .map(|(app, _)| app.as_str())
    }

    /// Whether no app was chosen, so the developer is left to list the item by hand.
    pub(crate) fn wires_nothing(&self) -> bool {
        self.apps.is_empty()
    }

    /// When no app was chosen, prints `note` and the line that lists the item in a server's
    /// mount list, such as `mount_slices! { domain_shop::slices::Mine }`, for the developer to
    /// paste; otherwise prints nothing.
    pub(crate) fn print_unwired(&self, ui: &Ui, note: &str) {
        if self.wires_nothing() {
            ui.note(note);
            ui.code(format!(
                "{}! {{ {} }}",
                self.item.kind().server_list().macro_name(),
                self.item.path()
            ));
        }
    }

    /// Adds the item to each chosen app's mount lists and reports each edit. A list that is
    /// absent, or no longer a plain braced list, is left as it is: the line to paste is printed
    /// beside a warning that says why. So is an app with no surface that serves the item.
    ///
    /// The first edit of a native crate's device list also makes that crate depend on the domain.
    ///
    /// # Errors
    /// [`CliError::Io`] when a file cannot be read or written, or [`CliError::TomlParse`] when a
    /// native crate's `Cargo.toml` cannot be read.
    #[instrument(skip_all, fields(item = self.item.path(), apps = self.apps.len()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    pub(crate) fn apply(&self, project: &Project, ui: &Ui) -> CliResult<()> {
        if self.apps.is_empty() {
            debug!("no app chosen: no mount list is edited");
        }
        for (app, lists) in &self.apps {
            if lists.is_empty() {
                self.warn_unserved(ui, app);
            }
            for list in lists {
                self.settle(&project.app_dir(app), app, *list, ui)?;
            }
        }
        Ok(())
    }

    /// Warns that the app `app` has no surface that serves the item, and prints the line to paste.
    fn warn_unserved(&self, ui: &Ui, app: &str) {
        let noun = self.item.kind().noun();
        warn!(
            app,
            kind = noun,
            "the app has no surface that serves the item; no mount list is edited"
        );
        ui.status(format!(
            "{} the app {app} has no surface that serves the new {noun}; list it by hand where it is served:",
            ui.warn("warning:"),
        ));
        ui.code(self.item.kind().server_list().line(self.item.path()));
    }

    /// Adds the item to `list` in the app `app` at `dir`, or says why it is left as it is.
    ///
    /// # Errors
    /// As [`Self::apply`].
    #[instrument(skip(self, dir, ui), fields(list = list.macro_name()))]
    fn settle(&self, dir: &Path, app: &str, list: MountList, ui: &Ui) -> CliResult<()> {
        let path = dir.join(list.file());
        let shown = format!("apps/{app}/{}", list.file());
        match read_and_insert(&path, list, self.item.path())? {
            MountInsert::Added(source) => {
                write_file(&path, &source)?;
                self.report_added(ui, list, &shown);
                if list == MountList::DeviceSlices {
                    self.depend_native_on_domain(dir, app, ui)?;
                }
            }
            MountInsert::AlreadyListed => self.report_listed(ui, list, &shown),
            MountInsert::Absent if list == MountList::Namespaces && !path.exists() => {
                self.note_no_schema(ui, app, &shown);
            }
            MountInsert::Absent => self.warn_unedited(ui, list, &shown, NO_SUCH_LIST),
            MountInsert::Unplain { why } => self.warn_unedited(ui, list, &shown, why),
        }
        Ok(())
    }

    /// Reports that `list` in the file `shown` now names the item.
    fn report_added(&self, ui: &Ui, list: MountList, shown: &str) {
        info!(file = shown, "added the item to the mount list");
        ui.status(format!(
            "added {} to `{}!` in {shown}",
            self.item.path(),
            list.macro_name()
        ));
    }

    /// Reports that `list` in the file `shown` already named the item.
    fn report_listed(&self, ui: &Ui, list: MountList, shown: &str) {
        info!(
            file = shown,
            "the mount list already names the item; left as it is"
        );
        ui.status(format!(
            "`{}!` in {shown} already lists {}",
            list.macro_name(),
            self.item.path()
        ));
    }

    /// Warns that `list` in the file `shown` is left as it is because of `why`, and prints the
    /// line to paste.
    fn warn_unedited(&self, ui: &Ui, list: MountList, shown: &str, why: &str) {
        warn!(
            file = shown,
            list = list.macro_name(),
            why,
            "the mount list was not edited; left as it is"
        );
        ui.status(format!(
            "{} {shown} was not edited: {why}. Add {} to its `{}!` by hand:",
            ui.warn("warning:"),
            self.item.path(),
            list.macro_name()
        ));
        ui.code(list.line(self.item.path()));
    }

    /// Says that the app `app` assembles no authorization schema yet, since it has no file
    /// `shown`, and that `fun add authz` writes one naming the new namespace; prints the line.
    fn note_no_schema(&self, ui: &Ui, app: &str, shown: &str) {
        info!(
            app,
            file = shown,
            "the app assembles no authorization schema yet; left to `fun add authz`"
        );
        ui.status(format!(
            "the app {app} assembles no authorization schema yet: run `fun add authz --app {app}`, which writes {shown} assembling every namespace of its domains, this one among them:"
        ));
        ui.code(MountList::Namespaces.line(self.item.path()));
    }

    /// Makes the native crate of the app at `dir` depend on the domain, asking for the feature
    /// its `slices` module is built under, so its device list can name the item; reported when
    /// it is added.
    ///
    /// # Errors
    /// [`CliError::Io`] or [`CliError::TomlParse`] when its `Cargo.toml` cannot be read, edited
    /// or written.
    #[instrument(
        skip(self, dir, ui),
        fields(path = %dir.join("native").join("Cargo.toml").display(), package = self.domain.package())
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    fn depend_native_on_domain(&self, dir: &Path, app: &str, ui: &Ui) -> CliResult<()> {
        let path = dir.join("native").join("Cargo.toml");
        let mut manifest = CrateManifest::load(&path)?;
        let features: Vec<&str> = DomainModule::Slices
            .gate()
            .map(DomainCargoFeature::name)
            .into_iter()
            .collect();
        if manifest.ensure_domain_dependency(&self.domain, NATIVE_DEPTH, &features)? {
            manifest.save()?;
            info!(
                app,
                package = self.domain.package(),
                "the native crate now depends on the domain"
            );
            ui.status(format!(
                "added the `{}` dependency to apps/{app}/native/Cargo.toml",
                self.domain.dependency_key()
            ));
        }
        Ok(())
    }
}

/// What adding `item` to `list` in the file at `path` comes to; a file that does not exist
/// declares no list, which is logged.
///
/// # Errors
/// [`CliError::Io`] when the file exists and cannot be read.
#[instrument(fields(path = %path.display(), list = list.macro_name()), skip(path, list))]
#[expect(
    clippy::cognitive_complexity,
    reason = "each tracing event's expansion is counted"
)]
fn read_and_insert(path: &Path, list: MountList, item: &str) -> CliResult<MountInsert> {
    match fs::read_to_string(path) {
        Ok(source) => Ok(list.insert(&source, item)),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            debug!(path = %path.display(), "the file of the list does not exist");
            Ok(MountInsert::Absent)
        }
        Err(error) => Err(CliError::Io {
            path: path.display().to_string(),
            reason: error.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::super::MountKind;
    use super::*;
    use crate::helpers::{ShopProject, logged};

    const LIB_WITH_ACTIONS: &str = "fundamental::mount_actions! {}\n";

    fn shop() -> DomainCrate {
        DomainCrate::scaffolded_as("shop")
    }

    /// The wiring of the item `Mine` of `kind` into `www`'s `lists`.
    fn wiring(kind: MountKind, lists: &[MountList]) -> MountWiring {
        MountWiring {
            item: MountedItem::new(kind, &shop(), "Mine"),
            domain: shop(),
            apps: vec![("www".to_owned(), lists.to_vec())],
        }
    }

    /// What applying `wiring` to `project` answered, with what it logged.
    fn applied(wiring: &MountWiring, project: &ShopProject) -> (CliResult<()>, String) {
        logged(|| wiring.apply(project.project(), &Ui::new(true)))
    }

    #[test]
    fn an_item_added_to_a_plain_list_is_written_and_logged_with_its_file() {
        let project = ShopProject::new();
        project.put("apps/www/src/lib.rs", LIB_WITH_ACTIONS);
        let (result, logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        result.unwrap();
        assert_eq!(
            project.read("apps/www/src/lib.rs"),
            "fundamental::mount_actions! { domain_shop::Mine }\n"
        );
        assert!(
            logs.contains("added the item to the mount list")
                && logs.contains("file=\"apps/www/src/lib.rs\""),
            "{logs}"
        );
    }

    #[test]
    fn reading_a_list_is_a_span_naming_the_item_its_file_and_macro() {
        let project = ShopProject::new();
        project.put("apps/www/src/lib.rs", LIB_WITH_ACTIONS);
        let (_result, logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        let span = format!(
            "read_and_insert{{item=\"domain_shop::Mine\" path={} list=\"mount_actions\"}}",
            project.path("apps/www/src/lib.rs").display()
        );
        assert!(logs.contains(&span), "{logs}");
    }

    #[test]
    fn an_item_the_list_already_names_is_left_and_logged() {
        let project = ShopProject::new();
        let listed = "fundamental::mount_actions! { domain_shop::Mine }\n";
        project.put("apps/www/src/lib.rs", listed);
        let (result, logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        result.unwrap();
        assert_eq!(project.read("apps/www/src/lib.rs"), listed);
        assert!(
            logs.contains("the mount list already names the item; left as it is"),
            "{logs}"
        );
    }

    #[test]
    fn a_file_that_declares_no_list_is_a_warning_that_says_so() {
        let project = ShopProject::new();
        let (result, logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        result.unwrap();
        assert_eq!(project.read("apps/www/src/lib.rs"), ShopProject::LIB);
        assert!(
            logs.contains("WARN")
                && logs.contains("the mount list was not edited; left as it is")
                && logs.contains("why=\"it declares no such list\"")
                && !logs.contains("plain braced"),
            "{logs}"
        );
    }

    #[test]
    fn a_list_declared_twice_is_a_warning_naming_why() {
        let project = ShopProject::new();
        let twice = format!("{LIB_WITH_ACTIONS}{LIB_WITH_ACTIONS}");
        project.put("apps/www/src/lib.rs", &twice);
        let (result, logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        result.unwrap();
        assert_eq!(project.read("apps/www/src/lib.rs"), twice);
        assert!(
            logs.contains("WARN")
                && logs.contains("the mount list was not edited; left as it is")
                && logs.contains("why=\"the list is declared more than once\""),
            "{logs}"
        );
    }

    #[test]
    fn an_app_with_no_surface_that_serves_the_item_is_a_warning_naming_it() {
        let project = ShopProject::new();
        let (result, logs) = applied(&wiring(MountKind::Action, &[]), &project);
        result.unwrap();
        assert_eq!(project.read("apps/www/src/lib.rs"), ShopProject::LIB);
        assert!(
            logs.contains("WARN")
                && logs.contains("the app has no surface that serves the item")
                && logs.contains("app=\"www\""),
            "{logs}"
        );
    }

    #[test]
    fn a_namespace_for_an_app_without_a_schema_writes_nothing_and_leaves_it_to_add_authz() {
        let project = ShopProject::new();
        let (result, logs) = applied(
            &wiring(MountKind::Namespace, &[MountList::Namespaces]),
            &project,
        );
        result.unwrap();
        assert!(!project.path("apps/www/src/authz.rs").exists());
        assert!(
            logs.contains("the app assembles no authorization schema yet")
                && logs.contains("app=\"www\"")
                && !logs.contains("WARN"),
            "{logs}"
        );
    }

    #[test]
    fn a_schema_whose_list_was_restructured_is_a_warning() {
        let project = ShopProject::new();
        project.put("apps/www/src/authz.rs", "fn assembled() {}\n");
        let (result, logs) = applied(
            &wiring(MountKind::Namespace, &[MountList::Namespaces]),
            &project,
        );
        result.unwrap();
        assert_eq!(project.read("apps/www/src/authz.rs"), "fn assembled() {}\n");
        assert!(
            logs.contains("WARN") && logs.contains("why=\"it declares no such list\""),
            "{logs}"
        );
    }

    #[test]
    fn no_app_chosen_edits_nothing_and_says_so() {
        let project = ShopProject::new();
        let unwired = MountWiring {
            apps: Vec::new(),
            ..wiring(MountKind::Action, &[])
        };
        assert!(unwired.wires_nothing());
        let (result, logs) = applied(&unwired, &project);
        result.unwrap();
        assert!(
            logs.contains("no app chosen: no mount list is edited"),
            "{logs}"
        );
    }

    #[test]
    fn a_list_file_that_cannot_be_read_is_an_io_error() {
        let project = ShopProject::new();
        project.remove("apps/www/src/lib.rs");
        project.put("apps/www/src/lib.rs/inside", "");
        let (result, _logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        let err = result.unwrap_err();
        assert!(
            matches!(&err, CliError::Io { path, .. } if path.ends_with("lib.rs")),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_007");
    }

    /// The project with a native crate for `www` whose device list is empty.
    fn native_project() -> ShopProject {
        let project = ShopProject::new();
        project.put(
            "apps/www/native/Cargo.toml",
            "[package]\nname = \"www-native\"\n\n[dependencies]\n",
        );
        project.put(
            "apps/www/native/src/lib.rs",
            "fundamental::mount_device_slices! {}\n",
        );
        project
    }

    #[test]
    fn a_slice_added_to_a_device_list_makes_the_native_crate_depend_on_the_domains_sync_feature() {
        let project = native_project();
        let (result, logs) = applied(
            &wiring(MountKind::Slice, &[MountList::DeviceSlices]),
            &project,
        );
        result.unwrap();
        assert_eq!(
            project.read("apps/www/native/src/lib.rs"),
            "fundamental::mount_device_slices! { domain_shop::slices::Mine }\n"
        );
        let manifest = project.read("apps/www/native/Cargo.toml");
        assert!(
            manifest.contains("domain_shop = { workspace = true, features = [\"sync\"] }"),
            "{manifest}"
        );
        assert!(
            logs.contains("the native crate now depends on the domain"),
            "{logs}"
        );
    }

    #[test]
    fn depending_the_native_crate_on_the_domain_is_a_span_naming_its_manifest() {
        let project = native_project();
        let (_result, logs) = applied(
            &wiring(MountKind::Slice, &[MountList::DeviceSlices]),
            &project,
        );
        let span = format!(
            "depend_native_on_domain{{app=\"www\" path={} package=\"domain_shop\"",
            project.path("apps/www/native/Cargo.toml").display()
        );
        assert!(logs.contains(&span), "{logs}");
    }

    #[test]
    fn a_native_crate_whose_manifest_is_missing_is_an_io_error() {
        let project = native_project();
        project.remove("apps/www/native/Cargo.toml");
        let (result, _logs) = applied(
            &wiring(MountKind::Slice, &[MountList::DeviceSlices]),
            &project,
        );
        let err = result.unwrap_err();
        assert!(
            matches!(&err, CliError::Io { path, .. } if path.ends_with("Cargo.toml")),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_007");
    }

    #[test]
    fn the_item_wired_is_an_action_by_its_crate_root_path() {
        assert_eq!(
            wiring(MountKind::Action, &[]).item.path(),
            "domain_shop::Mine"
        );
    }

    #[test]
    fn the_item_wired_is_a_slice_by_its_slices_module_path() {
        assert_eq!(
            wiring(MountKind::Slice, &[]).item.path(),
            "domain_shop::slices::Mine"
        );
    }
}
