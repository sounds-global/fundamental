//! [`MountWiring`]: the apps a generator adds its new item to, and the edit of their mount lists.

use std::path::Path;

use syn::Error;
use tracing::{debug, info, instrument, warn};

use super::{MountInsert, MountList, MountedItem, added_import, bare_name, imported_as};
use crate::CliResult;
use crate::commands::scaffold::PlanResolver;
use crate::helpers::{
    AppDomainFeatureEdit, CrateManifest, DomainCargoFeature, DomainCrate, DomainModule, Manifest,
    Project, ServingApps, read_if_present, write_file,
};
use crate::ui::Ui;

/// How many directories the native crate, `apps/<app>/native/`, lies below the workspace root.
const NATIVE_DEPTH: usize = 3;

/// Why a file that declares no such mount list, or does not exist, is left as it is.
const NO_SUCH_LIST: &str = "it declares no such list";

/// The apps chosen to serve a generated item, each with the mount lists it names it in, and the
/// edit of each manifest that asks the domain for the feature the item is built under.
///
/// Resolved before the generator writes anything, so a refused `--app` leaves the project as it
/// was; applied once the item exists.
#[derive(Debug)]
pub(crate) struct MountWiring {
    item: MountedItem,
    domain: DomainCrate,
    apps: Vec<(String, Vec<MountList>)>,
    /// One per chosen app whose mount lists name the item, for an item whose module its domain
    /// builds under a feature ([`MountKind::domain_feature`](super::MountKind::domain_feature)):
    /// the app's manifest with the edit staged on it, and the edit.
    asks: Vec<(CrateManifest, AppDomainFeatureEdit)>,
}

impl MountWiring {
    /// The apps that serve `item`, generated into `domain`: `flag`, else a multi-select at a
    /// terminal of the apps that depend on the domain and have a surface that serves the item,
    /// else none.
    ///
    /// For an item its domain builds under a feature, each chosen app that serves it is planned
    /// to ask its dependency on the domain for that feature; an app whose list lies in a file
    /// not written yet is left to the command that writes it, as [`Self::apply`] says.
    ///
    /// # Errors
    /// [`CliError::AppNotFound`](crate::CliError::AppNotFound) for an app in `flag` that `fun.toml` does not declare,
    /// [`CliError::AppWithoutDomain`](crate::CliError::AppWithoutDomain) for one that does not depend on `domain`,
    /// [`CliError::FileIo`](crate::CliError::FileIo) or [`CliError::TomlSyntax`](crate::CliError::TomlSyntax) for one whose `Cargo.toml` cannot be read or is not TOML,
    /// [`CliError::PromptFailed`](crate::CliError::PromptFailed), or a `fun.toml` that cannot be read.
    #[instrument(
        skip(resolver, project, domain, item),
        fields(package = domain.package(), item = item.path())
    )]
    pub(crate) fn resolve(
        resolver: &PlanResolver<'_>,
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
        let chosen = resolver.serving_apps(kind.noun(), flag, serving)?;
        let apps: Vec<(String, Vec<MountList>)> = chosen
            .into_iter()
            .map(|app| {
                let lists = kind.lists(&manifest, &app);
                (app, lists)
            })
            .collect();
        let asks = match kind.domain_feature() {
            Some(feature) => {
                let asking = apps
                    .iter()
                    .filter(|(app, lists)| names_the_item(&project.app_dir(app), lists))
                    .map(|(app, _)| app.as_str());
                AppDomainFeatureEdit::plan(project, domain, asking, feature)?
            }
            None => Vec::new(),
        };
        Ok(Self {
            item,
            domain: domain.clone(),
            apps,
            asks,
        })
    }

    /// Whether no app was chosen, so the developer is left to list the item by hand.
    pub(crate) fn wires_nothing(&self) -> bool {
        self.apps.is_empty()
    }

    /// When no app was chosen, prints `note` and the lines that list the item in a server's
    /// mount list, for the developer to paste: such as `mount_slices! { domain_shop::slices::Mine }`,
    /// or for an action its import, `use domain_shop::Mine;`, then `mount_actions! { Mine }`;
    /// otherwise prints nothing.
    pub(crate) fn print_unwired(&self, ui: &Ui, note: &str) {
        if self.wires_nothing() {
            ui.note(note);
            self.print_import(ui);
            ui.code(format!(
                "{}! {{ {} }}",
                self.item.kind().server_list().macro_name(),
                self.item.entry()
            ));
        }
    }

    /// Prints the lines that list the item in `list`, for the developer to paste: its import,
    /// for an item listed by its bare name, then the list naming it.
    fn print_paste(&self, ui: &Ui, list: MountList) {
        self.print_import(ui);
        ui.code(list.line(self.item.entry()));
    }

    /// Prints the item's import, for an item its list names by its bare name; nothing otherwise.
    fn print_import(&self, ui: &Ui) {
        if let Some(import) = self.item.import() {
            ui.code(import);
        }
    }

    /// Adds the item to each chosen app's mount lists and reports each edit. A list that is
    /// absent, or no longer a plain braced list, is left as it is: the line to paste is printed
    /// beside a warning that says why. So is an app with no surface that serves the item.
    ///
    /// The first edit of a native crate's device list also makes that crate depend on the domain.
    /// Then each app planned to ask the domain for the item's feature is made to ask for it.
    ///
    /// # Errors
    /// [`CliError::FileIo`](crate::CliError::FileIo) when a file cannot be read or written, or [`CliError::TomlParse`](crate::CliError::TomlParse) when a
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
        for (manifest, ask) in &self.asks {
            ask.apply(manifest, &self.domain, ui)?;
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
        self.print_paste(ui, self.item.kind().server_list());
    }

    /// Adds the item to `list` in the app `app` at `dir`, or says why it is left as it is.
    ///
    /// # Errors
    /// As [`Self::apply`].
    #[instrument(skip(self, dir, ui), fields(list = list.macro_name()))]
    fn settle(&self, dir: &Path, app: &str, list: MountList, ui: &Ui) -> CliResult<()> {
        let path = dir.join(list.file());
        let shown = format!("apps/{app}/{}", list.file());
        match read_and_insert(&path, list, &self.item)? {
            MountInsert::Imported { source, import } => {
                write_file(&path, &source)?;
                report_imported(ui, &shown, &import);
                self.report_added(ui, list, &shown);
            }
            MountInsert::Added(source) => {
                write_file(&path, &source)?;
                self.report_added(ui, list, &shown);
                if list == MountList::DeviceSlices {
                    self.depend_native_on_domain(dir, app, ui)?;
                }
            }
            MountInsert::AlreadyListed => self.report_listed(ui, list, &shown, self.item.entry()),
            MountInsert::ListedByPath => self.report_listed(ui, list, &shown, self.item.path()),
            MountInsert::Absent if list.file_written_later() && !path.exists() => {
                self.note_no_schema(ui, app, &shown);
            }
            MountInsert::Absent => self.warn_unedited(ui, list, &shown, NO_SUCH_LIST),
            MountInsert::Unplain { why } => self.warn_unedited(ui, list, &shown, why),
            MountInsert::NameTaken => {
                let why = format!(
                    "the name {} is taken by another item it imports or lists",
                    self.item.name()
                );
                self.warn_unedited(ui, list, &shown, &why);
            }
            MountInsert::Unparsed { why } => self.warn_unedited(ui, list, &shown, &why),
        }
        Ok(())
    }

    /// Reports that `list` in the file `shown` now names the item.
    fn report_added(&self, ui: &Ui, list: MountList, shown: &str) {
        info!(file = shown, "added the item to the mount list");
        ui.status(format!(
            "added {} to `{}!` in {shown}",
            self.item.entry(),
            list.macro_name()
        ));
    }

    /// Reports that `list` in the file `shown` already named the item, as `entry`.
    fn report_listed(&self, ui: &Ui, list: MountList, shown: &str, entry: &str) {
        info!(
            file = shown,
            entry, "the mount list already names the item; left as it is"
        );
        ui.status(format!(
            "`{}!` in {shown} already lists {entry}",
            list.macro_name()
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
            self.item.entry(),
            list.macro_name()
        ));
        self.print_paste(ui, list);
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
    /// [`CliError::FileIo`](crate::CliError::FileIo) or [`CliError::TomlParse`](crate::CliError::TomlParse) when its `Cargo.toml` cannot be read, edited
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

/// Reports that the file `shown` now has `import`, for its list to name the item bare.
fn report_imported(ui: &Ui, shown: &str, import: &str) {
    info!(file = shown, import, "added the item's import to the file");
    ui.status(format!("added `{import}` to {shown}"));
}

/// Whether the app at `dir` names the item in `lists` once wired: it has a list that serves it,
/// and every list that lies in a file written later ([`MountList::file_written_later`]) has that
/// file, as [`MountWiring::apply`] finds it.
fn names_the_item(dir: &Path, lists: &[MountList]) -> bool {
    !lists.is_empty()
        && lists
            .iter()
            .all(|list| !list.file_written_later() || dir.join(list.file()).is_file())
}

/// What adding `item` to `list` in the file at `path` comes to; a file that does not exist
/// declares no list, which is logged.
///
/// # Errors
/// [`CliError::FileIo`](crate::CliError::FileIo) when the file exists and cannot be read.
#[instrument(
    fields(path = %path.display(), list = list.macro_name(), item = item.path()),
    skip(path, list, item)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "each tracing event's expansion is counted"
)]
fn read_and_insert(path: &Path, list: MountList, item: &MountedItem) -> CliResult<MountInsert> {
    match read_if_present(path)? {
        Some(source) => Ok(insert_item(path, list, &source, item)),
        None => {
            debug!(path = %path.display(), "the file of the list does not exist");
            Ok(MountInsert::Absent)
        }
    }
}

/// What adding `item` to `list` in `source`, the file at `path`, comes to. An item its list
/// names by its path is added by its path. An action is imported beside the file's other
/// imports and added by its bare name, both in the one edited source.
///
/// An action is known as listed by its marker, in either spelling: by its path in the list, or
/// by its bare name with an import of that marker. Either is left as it is, and a file that
/// imports it already only gains the list entry. A file that imports or lists a different item
/// under the action's bare name is left as it is: a second import of the name would clash, and
/// no alias is written. Each of these is logged.
fn insert_item(path: &Path, list: MountList, source: &str, item: &MountedItem) -> MountInsert {
    let Some(import) = item.import() else {
        return list.insert(source, item.path());
    };
    match list.insert(source, item.path()) {
        MountInsert::Added(_) => {}
        MountInsert::AlreadyListed => {
            log_listed_by_path(path, item.path());
            return MountInsert::ListedByPath;
        }
        settled => return settled,
    }
    let bound = match imported_as(source, item.name()) {
        Ok(bound) => bound,
        Err(error) => return unparsed(&error),
    };
    if let Some(taken) = other_named(list, source, item, &bound) {
        log_name_taken(path, item.name(), taken);
        return MountInsert::NameTaken;
    }
    match list.insert(source, item.name()) {
        MountInsert::Added(listed) if imports(&bound, item) => {
            log_import_present(path, &import);
            MountInsert::Added(listed)
        }
        MountInsert::Added(listed) => MountInsert::Imported {
            source: added_import(&listed, &import),
            import,
        },
        settled => settled,
    }
}

/// The [`MountInsert::Unparsed`] for a file whose parse failed with `error`, its reason giving the
/// line and 1-based column of the failure.
fn unparsed(error: &Error) -> MountInsert {
    let at = error.span().start();
    MountInsert::Unparsed {
        why: format!(
            "it does not parse as Rust (line {}, column {}: {error}), so what it imports is unknown",
            at.line,
            at.column + 1
        ),
    }
}

/// Whether `bound`, the paths a file imports under `item`'s bare name, holds `item` itself.
fn imports(bound: &[String], item: &MountedItem) -> bool {
    bound.iter().any(|path| path == item.path())
}

/// A different item that `source` imports under `item`'s bare name, one of `bound`, or that
/// `list` names by it: an entry of another path ending in the name, or the bare name itself
/// when `source` does not import `item`. `None` when the name is free or is `item`'s.
fn other_named<'a>(
    list: MountList,
    source: &'a str,
    item: &MountedItem,
    bound: &'a [String],
) -> Option<&'a str> {
    let name = item.name();
    let imported = imports(bound, item);
    let listed = list
        .entries(source)
        .into_iter()
        .filter(move |entry| bare_name(entry) == name && (*entry != name || !imported));
    bound
        .iter()
        .map(String::as_str)
        .chain(listed)
        .find(|taken| *taken != item.path())
}

/// Logs that the file at `path` already imports or lists `taken` under the bare name `name`.
fn log_name_taken(path: &Path, name: &str, taken: &str) {
    debug!(
        path = %path.display(),
        name,
        taken,
        "the file imports or lists another item under the name; left as it is"
    );
}

/// Logs that the list in the file at `path` names an item it lists by its bare name by its
/// path, `entry`, as an older `fun` wrote it.
fn log_listed_by_path(path: &Path, entry: &str) {
    debug!(
        path = %path.display(),
        entry,
        "the mount list names the item by its path, not by its bare name; left as it is"
    );
}

/// Logs that the file at `path` already has the item's `import`.
fn log_import_present(path: &Path, import: &str) {
    debug!(
        path = %path.display(),
        import,
        "the file already imports the item; its import is left as it is"
    );
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::super::MountKind;
    use super::*;
    use crate::CliError;
    use crate::helpers::{ShopProject, assert_span, logged};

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
            asks: Vec::new(),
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
            "use domain_shop::Mine;\n\nfundamental::mount_actions! { Mine }\n"
        );
        assert!(
            logs.contains("added the item's import to the file")
                && logs.contains("added the item to the mount list")
                && logs.contains("file=\"apps/www/src/lib.rs\""),
            "{logs}"
        );
    }

    #[test]
    fn a_slice_is_added_by_its_path_with_no_import() {
        let project = ShopProject::new();
        project.put("apps/www/src/lib.rs", "fundamental::mount_slices! {}\n");
        let (result, logs) = applied(&wiring(MountKind::Slice, &[MountList::Slices]), &project);
        result.unwrap();
        assert_eq!(
            project.read("apps/www/src/lib.rs"),
            "fundamental::mount_slices! { domain_shop::slices::Mine }\n"
        );
        assert!(!logs.contains("import"), "{logs}");
    }

    #[test]
    fn an_action_imported_and_listed_by_its_bare_name_is_left_as_listed() {
        let project = ShopProject::new();
        let listed = "use domain_shop::Mine;\n\nfundamental::mount_actions! { Mine }\n";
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
    fn an_action_already_imported_is_only_added_to_the_list() {
        let project = ShopProject::new();
        project.put(
            "apps/www/src/lib.rs",
            "use domain_shop::Mine;\n\nfundamental::mount_actions! {}\n",
        );
        let (result, logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        result.unwrap();
        assert_eq!(
            project.read("apps/www/src/lib.rs"),
            "use domain_shop::Mine;\n\nfundamental::mount_actions! { Mine }\n"
        );
        assert!(
            !logs.contains("added the item's import to the file")
                && logs.contains("the file already imports the item; its import is left as it is")
                && logs.contains("import=\"use domain_shop::Mine;\""),
            "{logs}"
        );
    }

    #[test]
    fn an_action_imported_only_inside_a_module_gains_a_top_level_import() {
        let project = ShopProject::new();
        project.put(
            "apps/www/src/lib.rs",
            "mod inner {\n    use domain_shop::Mine;\n}\n\nfundamental::mount_actions! {}\n",
        );
        let (result, logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        result.unwrap();
        assert_eq!(
            project.read("apps/www/src/lib.rs"),
            "use domain_shop::Mine;\n\nmod inner {\n    use domain_shop::Mine;\n}\n\nfundamental::mount_actions! { Mine }\n"
        );
        assert!(
            logs.contains("added the item's import to the file")
                && !logs.contains("the file already imports the item"),
            "{logs}"
        );
    }

    #[test]
    fn an_action_imported_in_a_group_and_listed_by_its_bare_name_is_left_as_listed() {
        let project = ShopProject::new();
        let listed =
            "use domain_shop::{Mine, Other};\n\nfundamental::mount_actions! { Other, Mine }\n";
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
    fn an_action_added_beside_crate_qualified_entries_leaves_them_as_they_are() {
        let project = ShopProject::new();
        project.put(
            "apps/www/src/lib.rs",
            "fundamental::mount_actions! { domain_shop::Other }\n",
        );
        let (result, _logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        result.unwrap();
        assert_eq!(
            project.read("apps/www/src/lib.rs"),
            "use domain_shop::Mine;\n\nfundamental::mount_actions! { domain_shop::Other, Mine }\n"
        );
    }

    /// Applies the wiring of the action `Mine` to a library `lib` that already takes its name;
    /// asserts the library is left as it was and the warning says the name is taken.
    fn assert_name_taken(lib: &str) {
        let project = ShopProject::new();
        project.put("apps/www/src/lib.rs", lib);
        let (result, logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        result.unwrap();
        assert_eq!(project.read("apps/www/src/lib.rs"), lib);
        assert!(
            logs.contains("WARN")
                && logs.contains("the mount list was not edited; left as it is")
                && logs
                    .contains("why=\"the name Mine is taken by another item it imports or lists\"")
                && !logs.contains("already names the item"),
            "{logs}"
        );
    }

    #[test]
    fn an_action_whose_name_another_domain_serves_by_import_is_left_to_the_developer() {
        assert_name_taken("use domain_bill::Mine;\n\nfundamental::mount_actions! { Mine }\n");
    }

    #[test]
    fn an_action_whose_name_another_import_holds_is_left_to_the_developer() {
        assert_name_taken("use domain_bill::Mine;\n\nfundamental::mount_actions! {}\n");
    }

    #[test]
    fn an_action_whose_name_a_renamed_import_holds_is_left_to_the_developer() {
        assert_name_taken("use domain_bill::Thing as Mine;\n\nfundamental::mount_actions! {}\n");
    }

    #[test]
    fn an_action_whose_name_another_domain_serves_by_path_is_left_to_the_developer() {
        assert_name_taken("fundamental::mount_actions! { domain_bill::Mine }\n");
    }

    #[test]
    fn an_action_listed_bare_with_no_import_of_its_marker_is_left_to_the_developer() {
        assert_name_taken("use domain_bill::*;\n\nfundamental::mount_actions! { Mine }\n");
    }

    #[test]
    fn a_library_that_does_not_parse_is_left_with_a_warning() {
        let project = ShopProject::new();
        let broken = "use domain_shop::{;\n\nfundamental::mount_actions! {}\n";
        project.put("apps/www/src/lib.rs", broken);
        let (result, logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        result.unwrap();
        assert_eq!(project.read("apps/www/src/lib.rs"), broken);
        assert!(
            logs.contains("WARN") && logs.contains("does not parse as Rust (line 1, column "),
            "{logs}"
        );
    }

    #[test]
    fn reading_a_list_is_a_span_naming_the_item_its_file_and_macro() {
        let project = ShopProject::new();
        project.put("apps/www/src/lib.rs", LIB_WITH_ACTIONS);
        let (_result, logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        assert_span(
            &logs,
            "read_and_insert",
            &[
                ("item", "\"domain_shop::Mine\""),
                (
                    "path",
                    &project.path("apps/www/src/lib.rs").display().to_string(),
                ),
                ("list", "\"mount_actions\""),
            ],
        );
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
            logs.contains("the mount list already names the item; left as it is")
                && logs.contains(
                    "the mount list names the item by its path, not by its bare name; left as it is"
                )
                && logs.contains("entry=\"domain_shop::Mine\""),
            "{logs}"
        );
    }

    #[test]
    fn an_action_listed_by_its_bare_name_is_reported_by_that_name() {
        let project = ShopProject::new();
        project.put(
            "apps/www/src/lib.rs",
            "use domain_shop::Mine;\n\nfundamental::mount_actions! { Mine }\n",
        );
        let (result, logs) = applied(&wiring(MountKind::Action, &[MountList::Actions]), &project);
        result.unwrap();
        assert!(
            logs.contains("entry=\"Mine\"") && !logs.contains("by its path"),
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

    /// The wiring of the event `Mine` into `www`'s `mount_messages!`, planned to ask the domain
    /// for `events` in `www`'s manifest.
    fn event_wiring_with_its_ask(project: &ShopProject) -> MountWiring {
        let mut manifest =
            CrateManifest::load(&project.path("apps/www/Cargo.toml")).expect("www's manifest");
        let ask = AppDomainFeatureEdit::plan_in(
            "www",
            &mut manifest,
            false,
            &shop(),
            DomainCargoFeature::Events,
        )
        .expect("planned");
        MountWiring {
            asks: vec![(manifest, ask)],
            ..wiring(MountKind::Event, &[MountList::Messages])
        }
    }

    #[test]
    fn applying_makes_the_app_ask_the_domain_for_the_items_feature() {
        let project = ShopProject::new();
        project.put("apps/www/src/lib.rs", "fundamental::mount_messages! {}\n");
        let (result, logs) = applied(&event_wiring_with_its_ask(&project), &project);
        result.unwrap();
        let manifest = project.read("apps/www/Cargo.toml");
        assert!(
            manifest.contains(
                "domain_shop = { workspace = true, features = [\"events\", \"server\"] }"
            ),
            "{manifest}"
        );
        let listed = logs
            .find("added the item to the mount list")
            .expect("the list is edited");
        let asked = logs
            .find("the app now asks the domain for the feature")
            .expect("the feature is asked for");
        assert!(listed < asked, "the list is edited first: {logs}");
    }

    #[test]
    fn an_app_whose_list_lies_in_a_file_not_written_yet_does_not_name_the_item() {
        let project = ShopProject::new();
        assert!(!names_the_item(
            &project.path("apps/www"),
            &[MountList::Namespaces]
        ));
    }

    #[test]
    fn an_app_whose_list_lies_in_a_file_written_later_names_the_item_once_it_exists() {
        let project = ShopProject::new();
        project.put("apps/www/src/authz.rs", "    assemble_schema! {}\n");
        assert!(names_the_item(
            &project.path("apps/www"),
            &[MountList::Namespaces]
        ));
    }

    #[test]
    fn an_app_with_no_list_that_serves_the_item_does_not_name_it() {
        let project = ShopProject::new();
        assert!(!names_the_item(&project.path("apps/www"), &[]));
    }

    #[test]
    fn an_app_with_a_list_in_its_library_names_the_item() {
        let project = ShopProject::new();
        assert!(names_the_item(
            &project.path("apps/www"),
            &[MountList::Messages]
        ));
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
            matches!(&err, CliError::FileIo { path, .. } if path.ends_with("lib.rs")),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_102");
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
        assert_span(
            &logs,
            "depend_native_on_domain",
            &[
                ("app", "\"www\""),
                (
                    "path",
                    &project
                        .path("apps/www/native/Cargo.toml")
                        .display()
                        .to_string(),
                ),
                ("package", "\"domain_shop\""),
            ],
        );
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
            matches!(&err, CliError::FileIo { path, .. } if path.ends_with("Cargo.toml")),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_102");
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
