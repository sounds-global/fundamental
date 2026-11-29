//! [`MountWiring`]: the apps a generator adds its new item to, and the edit of their mount lists.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use console::user_attended;
use tracing::{debug, info, instrument, warn};

use super::{MountInsert, MountList, MountedItem};
use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};
use crate::helpers::{CrateManifest, DomainCrate, Manifest, Project, ServingApps, write_file};
use crate::ui::Ui;
use crate::{CliError, CliResult};

/// How many directories the native crate, `apps/<app>/native/`, lies below the workspace root.
const NATIVE_DEPTH: usize = 3;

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
        let chosen = PlanResolver::new(prompts, user_attended()).serving_apps(
            kind.noun(),
            flag,
            &serving,
        )?;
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

    /// Whether no app was chosen, so the developer is left to list the item by hand.
    pub(crate) fn wires_nothing(&self) -> bool {
        self.apps.is_empty()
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
            MountInsert::Absent => self.warn_unedited(ui, list, &shown, "it declares no such list"),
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
            why, "the mount list is not a plain braced list; left as it is"
        );
        ui.status(format!(
            "{} {shown} was not edited: {why}. Add {} to its `{}!` by hand:",
            ui.warn("warning:"),
            self.item.path(),
            list.macro_name()
        ));
        ui.code(list.line(self.item.path()));
    }

    /// Makes the native crate of the app at `dir` depend on the domain, so its device list can
    /// name the item; reported when it is added.
    ///
    /// # Errors
    /// [`CliError::Io`] or [`CliError::TomlParse`] when its `Cargo.toml` cannot be read, edited
    /// or written.
    fn depend_native_on_domain(&self, dir: &Path, app: &str, ui: &Ui) -> CliResult<()> {
        let path = dir.join("native").join("Cargo.toml");
        let mut manifest = CrateManifest::load(&path)?;
        if manifest.ensure_domain_dependency(&self.domain, NATIVE_DEPTH)? {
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
