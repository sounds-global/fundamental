//! The [`Project`] handle: the root of the Fundamental project a command operates on.

use std::env;
use std::fs::read_dir;
use std::path::{Path, PathBuf};

use tracing::{debug, instrument, warn};

use super::{DomainEntry, DomainListing};
use crate::CliError;
use crate::helpers::{AppDomains, CrateManifest, DomainCrate};

const MARKER: &str = fundamental_manifest::Manifest::FILE;

/// A located Fundamental project: the directory containing `fun.toml`.
#[derive(Debug, Clone)]
pub(crate) struct Project {
    root: PathBuf,
}

impl Project {
    /// Locate the project by walking up from the current directory to the first holding `fun.toml`.
    ///
    /// # Errors
    /// [`CliError::NotInProject`] if no ancestor holds one, [`CliError::FileIo`] if the cwd cannot be read.
    #[instrument]
    pub(crate) fn discover() -> Result<Self, CliError> {
        let start = env::current_dir().map_err(|e| CliError::file_io(Path::new("."), e))?;
        Self::discover_from(&start)
    }

    /// Walk up from `start` to the first directory containing `fun.toml`.
    ///
    /// # Errors
    /// [`CliError::NotInProject`] if neither `start` nor any ancestor holds one.
    pub(crate) fn discover_from(start: &Path) -> Result<Self, CliError> {
        let root = fundamental_manifest::Manifest::find_root(start).map_err(|cause| {
            debug!(start = %start.display(), %cause, "no project root");
            CliError::NotInProject {
                start: start.display().to_string(),
            }
        })?;
        debug!(root = %root.display(), "located project root");
        Ok(Self { root })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn manifest_path(&self) -> PathBuf {
        self.root.join(MARKER)
    }

    /// `apps/<app>`, whether or not it exists.
    pub(crate) fn app_dir(&self, app: &str) -> PathBuf {
        self.root.join("apps").join(app)
    }

    /// `apps/<app>` when the app has a directory of its own. One without, as an instance of
    /// another app or a name that is no app's, has none, which is logged.
    pub(crate) fn own_app_dir(&self, app: &str) -> Option<PathBuf> {
        let dir = self.app_dir(app);
        if dir.is_dir() {
            return Some(dir);
        }
        debug!(app, app_dir = %dir.display(), "the app has no directory of its own");
        None
    }

    /// `domain/`, whether or not it exists: a crate itself, a directory of crates, or absent.
    pub(crate) fn domain_dir(&self) -> PathBuf {
        self.root.join("domain")
    }

    /// The project's domain crates: `domain/` itself, or each `domain/<name>/`.
    ///
    /// A listing is never an error: what cannot be read is left out and logged with its cause, a
    /// missing `domain/` at `debug` and every other failure at `warn`.
    #[instrument(skip(self), fields(root = %self.root.display()))]
    pub(crate) fn domain_crates(&self) -> DomainListing {
        DomainListing::read(self.domain_dir())
    }

    /// The domain crate `choose` answers among the project's, read.
    ///
    /// The one place a command's one domain is listed, chosen and read: a generator chooses by
    /// name or a select. Its span carries the root; the caller's span carries what was asked
    /// for, and the dispatch in `Cli::run` logs an error.
    ///
    /// # Errors
    /// What `choose` refuses, [`CliError::FileIo`] or [`CliError::TomlSyntax`] when the chosen
    /// crate's `Cargo.toml` cannot be read or is not valid TOML, and [`CliError::TomlParse`] when
    /// it names no package.
    #[instrument(level = "debug", skip(self, choose), fields(root = %self.root.display()))]
    pub(crate) fn domain_chosen(
        &self,
        choose: impl for<'c> FnOnce(&'c DomainListing) -> Result<&'c DomainEntry, CliError>,
    ) -> Result<DomainCrate, CliError> {
        let crates = self.domain_crates();
        let entry = choose(&crates)?;
        DomainCrate::read(&self.root, entry.dir())
    }

    /// The domain crates `choose` answers among the project's, each read, in the order chosen.
    ///
    /// The one place an app's domains are listed, chosen and read: `fun add app` and
    /// `fun add surface web` choose by name or a multi-select. Its span carries the root; the
    /// caller's span carries what was asked for, and the dispatch in `Cli::run` logs an error.
    ///
    /// # Errors
    /// What `choose` refuses, [`CliError::NoDomainChosen`] when it answers with none,
    /// [`CliError::UndeclaredDomain`] when the root manifest's `[workspace.dependencies]` does
    /// not declare one of them (the single crate at `domain/` needs no such line), and
    /// [`CliError::FileIo`] or [`CliError::TomlParse`] when a chosen crate's `Cargo.toml` cannot be read or names no
    /// package.
    #[instrument(level = "debug", skip(self, choose), fields(root = %self.root.display()))]
    pub(crate) fn domains_chosen(
        &self,
        choose: impl for<'c> FnOnce(&'c DomainListing) -> Result<Vec<&'c DomainEntry>, CliError>,
    ) -> Result<AppDomains, CliError> {
        let crates = self.domain_crates();
        let read = choose(&crates)?
            .into_iter()
            .map(|entry| DomainCrate::read(&self.root, entry.dir()))
            .collect::<Result<Vec<_>, _>>()?;
        let domains = AppDomains::from_crates(read).ok_or_else(|| none_chosen(&crates))?;
        domains.require_own_names()?;
        Ok(domains)
    }

    /// The project's domain crates that the app's `Cargo.toml` depends on, in the order the
    /// manifest names them: the order the app was created with.
    ///
    /// Two crates the manifest would name by the same key (the alias `domain`) count as the
    /// first of them the project lists. When the manifest cannot be read or names none of the project's domain
    /// crates, the project's only domain crate stands in, so a hint names a crate that exists; a
    /// project with none or several falls back to the single `domain`, never read. Each fallback
    /// is a warning carrying what chose it. Every domain crate is read at most once.
    #[instrument(skip(self), fields(root = %self.root.display()))]
    pub(crate) fn app_domains(&self, app: &str) -> AppDomains {
        let named = self.app_dependency_names(app);
        let crates = self.domain_crates();
        let mut depended: Vec<DomainCrate> = Vec::new();
        let mut read = Vec::with_capacity(crates.len());
        for entry in crates.iter() {
            match self.read_domain(entry.name(), entry.dir()) {
                Some(domain) if names_apart(&named, &depended, &domain) => depended.push(domain),
                unnamed => read.push((entry.name(), entry.dir(), unnamed)),
            }
        }
        log_depended(app, depended.len());
        depended.sort_by_key(|domain| position_in(&named, domain));
        AppDomains::from_crates(depended)
            .unwrap_or_else(|| AppDomains::one(self.unnamed_domain(read, named.len())))
    }

    /// The domain crate that stands in for an app whose manifest names none of `crates`.
    ///
    /// `crates` holds each domain crate of the project with what reading it gave. The only crate
    /// of the project when it has exactly one: as it was read, or named after its directory when
    /// it could not be read. The single `domain`, never read, otherwise.
    fn unnamed_domain(
        &self,
        crates: Vec<(&str, &Path, Option<DomainCrate>)>,
        dependencies: usize,
    ) -> DomainCrate {
        let domains = crates.len();
        let only = only_crate(crates);
        warn!(
            dependencies,
            domains,
            only = only.as_ref().map(|(name, _, _)| *name),
            "the app names none of the project's domain crates; falling back to the only one, or to the single `domain`"
        );
        only.map_or_else(DomainCrate::single, |(name, dir, domain)| {
            domain.unwrap_or_else(|| self.unread_domain(name, dir))
        })
    }

    /// The crate at `dir` that could not be read: named after its directory, or the single `domain`.
    fn unread_domain(&self, name: &str, dir: &Path) -> DomainCrate {
        let single = dir == self.domain_dir();
        debug!(
            domain = name,
            single, "an unread domain crate is named after where it lies"
        );
        if single {
            DomainCrate::single()
        } else {
            DomainCrate::unread(name)
        }
    }

    /// The names the app's `Cargo.toml` gives its dependencies, in its order; none, with a
    /// warning, when it cannot be read.
    #[instrument(skip(self))]
    fn app_dependency_names(&self, app: &str) -> Vec<String> {
        let path = self.app_dir(app).join("Cargo.toml");
        CrateManifest::load(&path)
            .inspect_err(|error| {
                warn!(path = %path.display(), ?error, "app manifest unreadable; no domain crate is read from it");
            })
            .map(|manifest| manifest.dependency_names())
            .unwrap_or_default()
    }

    /// The domain crate at `dir`; one that cannot be read is logged, here and nowhere else.
    #[instrument(skip(self), fields(dir = %dir.display()))]
    fn read_domain(&self, name: &str, dir: &Path) -> Option<DomainCrate> {
        DomainCrate::read(&self.root, dir)
            .inspect(|domain| {
                debug!(
                    key = domain.dependency_key(),
                    "read a domain crate of the project"
                )
            })
            .inspect_err(|error| {
                warn!(
                    domain = name,
                    ?error,
                    "unreadable domain crate; nothing is read from it"
                )
            })
            .ok()
    }

    /// The apps that define a `seeds/` directory, sorted.
    pub(crate) fn apps_with_seeds(&self) -> Vec<String> {
        self.apps_matching(|dir| dir.join("seeds").is_dir())
    }

    /// The apps that ship a `commands` binary (`src/bin/commands.rs` or `src/bin/commands/main.rs`), sorted.
    pub(crate) fn apps_with_commands(&self) -> Vec<String> {
        self.apps_matching(|dir| {
            let bin = dir.join("src").join("bin");
            bin.join("commands.rs").is_file() || bin.join("commands").join("main.rs").is_file()
        })
    }

    /// The apps that have a migration binary (`<app>-migrate`, or `migrate`), declared as a
    /// `[[bin]]` or found by cargo under `src/bin/`, sorted.
    pub(crate) fn apps_with_migrator(&self) -> Vec<String> {
        self.apps_matching(|dir| {
            dir.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|app| super::resolve_app_bin(self, app, "migrate").is_ok())
        })
    }

    fn apps_matching(&self, predicate: impl Fn(&Path) -> bool) -> Vec<String> {
        let apps_dir = self.root.join("apps");
        let Ok(entries) = read_dir(&apps_dir) else {
            debug!(apps_dir = %apps_dir.display(), "no apps directory");
            return Vec::new();
        };
        let mut apps: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|e| predicate(&e.path()))
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .collect();
        apps.sort();
        apps
    }
}

/// The refusal of a choice of domains that answered with none of `crates`, logged.
fn none_chosen(crates: &DomainListing) -> CliError {
    let domains = crates.names().collect::<Vec<_>>().join(", ");
    debug!(domains, "refused: no domain was chosen for the app");
    CliError::NoDomainChosen { domains }
}

/// Logs how many of the project's domains the app's manifest names.
fn log_depended(app: &str, depended: usize) {
    debug!(
        app,
        depended, "read which of the project's domains the app depends on"
    );
}

/// Whether the app whose dependencies are `named` depends on `domain` under a key that none of
/// the domains already found to be `depended` on has.
fn names_apart(named: &[String], depended: &[DomainCrate], domain: &DomainCrate) -> bool {
    let key = domain.dependency_key();
    position_in(named, domain).is_some() && depended.iter().all(|held| held.dependency_key() != key)
}

/// Where the app whose dependencies are `named`, in its manifest's order, names `domain`.
fn position_in(named: &[String], domain: &DomainCrate) -> Option<usize> {
    let key = domain.dependency_key();
    named.iter().position(|name| name == key)
}

/// The one item of `crates`; none when there are no crates or several.
fn only_crate<T>(crates: Vec<T>) -> Option<T> {
    <[T; 1]>::try_from(crates).ok().map(|[only]| only)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::{DomainsProject, ShopProject, assert_span, logged};
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn discovers_root_from_a_nested_subdirectory() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        fs::write(root.join(MARKER), "[project]\n").unwrap();
        let nested = root.join("apps").join("main").join("src");
        fs::create_dir_all(&nested).unwrap();

        let project = Project::discover_from(&nested).expect("should find the root");
        assert_eq!(
            fs::canonicalize(project.manifest_path()).unwrap(),
            fs::canonicalize(root.join(MARKER)).unwrap()
        );
    }

    #[test]
    fn errors_when_no_marker_is_found() {
        let tmp = TempDir::new().unwrap();
        let err = Project::discover_from(tmp.path()).expect_err("no marker present");
        assert!(matches!(err, CliError::NotInProject { .. }));
    }

    #[test]
    fn app_dir_is_under_apps() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        assert_eq!(project.app_dir("billing"), tmp.path().join("apps/billing"));
    }

    #[test]
    fn an_app_with_a_directory_has_it_as_its_own() {
        let shop = ShopProject::new();
        assert_eq!(
            shop.project().own_app_dir("www"),
            Some(shop.path("apps/www"))
        );
    }

    #[test]
    fn an_app_without_a_directory_has_none_of_its_own() {
        let shop = ShopProject::new();
        assert_eq!(shop.project().own_app_dir("www-eu"), None);
    }

    #[test]
    fn an_app_without_a_directory_is_logged_with_its_name() {
        let shop = ShopProject::new();
        let (_, logs) = logged(|| shop.project().own_app_dir("www-eu"));
        assert!(
            logs.contains("the app has no directory of its own") && logs.contains("www-eu"),
            "{logs}"
        );
    }

    #[test]
    fn domain_crates_lists_the_crates_under_the_projects_domain_directory() {
        let fixture = DomainsProject::new(&["shared", "layer0"]);
        let crates = fixture.project().domain_crates();
        assert_eq!(
            crates.pick(Some("layer0")).unwrap(),
            &DomainEntry::new("layer0", fixture.path("domain/layer0"))
        );
        assert_eq!(crates.names().collect::<Vec<_>>(), ["layer0", "shared"]);
    }

    #[test]
    fn domain_crates_spans_the_project_root() {
        let fixture = DomainsProject::new(&["shared"]);
        let ((), text) = logged(|| {
            fixture.project().domain_crates();
        });
        assert_span(
            &text,
            "domain_crates",
            &[("root", &fixture.project().root().display().to_string())],
        );
    }

    #[test]
    fn domain_crates_of_a_project_without_one_names_its_domain_directory() {
        let fixture = DomainsProject::new(&[]);
        let err = fixture.project().domain_crates().pick(None).unwrap_err();
        let expected = fixture.path("domain").display().to_string();
        assert!(matches!(&err, CliError::NoDomainCrate { domain } if *domain == expected));
    }

    #[test]
    fn a_domain_is_chosen_among_the_projects_listing_and_read() {
        let shop = ShopProject::new();
        let domain = shop
            .project()
            .domain_chosen(|crates| {
                assert_eq!(crates.names().collect::<Vec<_>>(), ["shop"]);
                Ok(crates.get(0).expect("the one domain"))
            })
            .expect("the chosen crate");
        assert_eq!(domain.package(), "domain_shop");
    }

    #[test]
    fn choosing_a_domain_opens_a_debug_span_naming_the_root_and_logs_no_refusal() {
        let shop = ShopProject::new();
        let (chosen, logs) = logged(|| {
            shop.project().domain_chosen(|_crates| {
                Err(CliError::PromptFailed {
                    reason: "no terminal".to_string(),
                    source: None,
                })
            })
        });
        assert!(chosen.is_err());
        let opened = logs
            .lines()
            .find(|line| line.contains("domain_chosen{"))
            .unwrap_or_else(|| panic!("no domain_chosen span: {logs}"));
        assert!(opened.contains("DEBUG"), "{logs}");
        assert_span(
            opened,
            "domain_chosen",
            &[("root", &shop.project().root().display().to_string())],
        );
        assert!(!logs.contains("ERROR"), "{logs}");
    }

    #[test]
    fn a_refused_choice_of_domain_reads_no_crate() {
        use fundamental::core::Error as _;

        let shop = ShopProject::new();
        let error = shop
            .project()
            .domain_chosen(|_crates| {
                Err(CliError::PromptFailed {
                    reason: "no terminal".to_string(),
                    source: None,
                })
            })
            .expect_err("the refusal of the choice");
        assert!(matches!(error, CliError::PromptFailed { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_003");
    }

    #[test]
    fn apps_with_seeds_lists_only_apps_that_have_a_seeds_dir() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        fs::create_dir_all(tmp.path().join("apps/main/seeds")).unwrap();
        fs::create_dir_all(tmp.path().join("apps/worker/src")).unwrap();
        fs::create_dir_all(tmp.path().join("apps/billing/seeds")).unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        assert_eq!(project.apps_with_seeds(), vec!["billing", "main"]);
    }

    #[test]
    fn apps_with_seeds_is_empty_without_an_apps_dir() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        assert!(project.apps_with_seeds().is_empty());
    }

    #[test]
    fn apps_with_commands_lists_only_apps_that_ship_a_commands_bin() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        fs::create_dir_all(tmp.path().join("apps/main/src/bin")).unwrap();
        fs::write(
            tmp.path().join("apps/main/src/bin/commands.rs"),
            "fn main() {}",
        )
        .unwrap();
        fs::create_dir_all(tmp.path().join("apps/worker/src")).unwrap();
        fs::create_dir_all(tmp.path().join("apps/billing/src/bin")).unwrap();
        fs::write(
            tmp.path().join("apps/billing/src/bin/commands.rs"),
            "fn main() {}",
        )
        .unwrap();
        fs::create_dir_all(tmp.path().join("apps/ledger/src/bin/commands")).unwrap();
        fs::write(
            tmp.path().join("apps/ledger/src/bin/commands/main.rs"),
            "fn main() {}",
        )
        .unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        assert_eq!(
            project.apps_with_commands(),
            vec!["billing", "ledger", "main"]
        );
    }

    #[test]
    fn apps_with_commands_is_empty_without_an_apps_dir() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        assert!(project.apps_with_commands().is_empty());
    }

    #[test]
    fn the_only_domain_crate_is_read_when_none_is_named() {
        let shop = ShopProject::new();
        let project = shop.project();
        let domain = project
            .domain_chosen(|crates| crates.pick(None))
            .expect("the only crate");
        assert_eq!(
            (domain.package(), domain.dir()),
            ("domain_shop", "domain/shop")
        );
    }

    #[test]
    fn a_project_with_no_domain_crate_has_none_to_read() {
        use fundamental::core::Error as _;

        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        let error = project
            .domain_chosen(|crates| crates.pick(None))
            .expect_err("no domain crate");
        assert!(matches!(error, CliError::NoDomainCrate { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_052");
    }

    #[test]
    fn a_domain_crate_that_names_no_package_cannot_be_read() {
        use fundamental::core::Error as _;

        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("domain/shop/Cargo.toml", "[features]\n");
        let error = project
            .domain_chosen(|crates| crates.pick(None))
            .expect_err("no package name");
        assert!(matches!(error, CliError::TomlParse { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_011");
    }

    /// A project with the readable domain crates `shared` and `billing`, each declared by the
    /// workspace as a dependency.
    fn shared_and_billing() -> ShopProject {
        let shop = ShopProject::new();
        shop.remove("domain/shop/Cargo.toml");
        for name in ["shared", "billing"] {
            shop.put(
                &format!("domain/{name}/Cargo.toml"),
                &format!("[package]\nname = \"domain_{name}\"\n"),
            );
        }
        shop.put(
            "Cargo.toml",
            "[workspace.dependencies]\ndomain_shared = { path = \"domain/shared\" }\n\
             domain_billing = { path = \"domain/billing\" }\n",
        );
        shop
    }

    /// The one domain crate the app depends on.
    fn app_domain(project: &Project, app: &str) -> DomainCrate {
        let domains = project.app_domains(app);
        assert_eq!(domains.iter().count(), 1, "{domains:?}");
        domains.first().clone()
    }

    /// `www` depending on each of `keys` through the workspace.
    fn www_depending_on(shop: &ShopProject, keys: &[&str]) {
        let lines: String = keys
            .iter()
            .map(|key| format!("{key} = {{ workspace = true }}\n"))
            .collect();
        shop.put("apps/www/Cargo.toml", &format!("[dependencies]\n{lines}"));
    }

    #[test]
    fn an_app_that_names_two_domains_depends_on_both_in_the_order_it_names_them() {
        let shop = shared_and_billing();
        www_depending_on(&shop, &["domain_shared", "domain_billing"]);
        assert_eq!(
            shop.project().app_domains("www").packages(),
            "domain_shared, domain_billing"
        );
    }

    #[test]
    fn an_app_that_names_two_domains_as_the_project_lists_them_keeps_that_order() {
        let shop = shared_and_billing();
        www_depending_on(&shop, &["domain_billing", "domain_shared"]);
        assert_eq!(
            shop.project().app_domains("www").packages(),
            "domain_billing, domain_shared"
        );
    }

    #[test]
    fn an_app_that_names_one_of_two_domains_depends_on_that_one_alone() {
        let shop = shared_and_billing();
        www_depending_on(&shop, &["domain_shared"]);
        assert_eq!(
            shop.project().app_domains("www").packages(),
            "domain_shared"
        );
    }

    #[test]
    fn two_domains_an_app_would_name_by_the_same_alias_count_as_the_first() {
        let shop = shared_and_billing();
        shop.put("Cargo.toml", "[workspace]\n");
        shop.put(
            "apps/www/Cargo.toml",
            "[dependencies]\ndomain = { package = \"domain_billing\", path = \"../../domain/billing\" }\n",
        );
        assert_eq!(
            shop.project().app_domains("www").packages(),
            "domain_billing"
        );
    }

    #[test]
    fn the_domains_an_app_depends_on_are_logged_with_their_count() {
        let shop = shared_and_billing();
        www_depending_on(&shop, &["domain_shared", "domain_billing"]);
        let (_domains, logs) = logged(|| shop.project().app_domains("www"));
        assert!(logs.contains("depended=2"), "{logs}");
    }

    #[test]
    fn several_chosen_domains_are_refused_when_the_workspace_declares_one_of_them_not() {
        use fundamental::core::Error as _;

        let shop = shared_and_billing();
        shop.put(
            "Cargo.toml",
            "[workspace.dependencies]\ndomain_shared = { path = \"domain/shared\" }\n",
        );
        let error = shop
            .project()
            .domains_chosen(|crates| Ok(crates.iter().collect()))
            .expect_err("billing is not declared");
        assert!(
            matches!(&error, CliError::UndeclaredDomain { package, line }
                if package == "domain_billing"
                    && line == "domain_billing = { path = \"domain/billing\" }"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_089");
    }

    #[test]
    fn one_chosen_domain_the_workspace_does_not_declare_is_refused() {
        use fundamental::core::Error as _;

        let shop = shared_and_billing();
        shop.put("Cargo.toml", "[workspace]\n");
        let error = shop
            .project()
            .domains_chosen(|crates| crates.pick(Some("billing")).map(|one| vec![one]))
            .expect_err("billing is not declared");
        assert!(
            matches!(&error, CliError::UndeclaredDomain { package, .. } if package == "domain_billing"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_089");
    }

    #[test]
    fn the_single_domain_chosen_is_depended_on_as_domain() {
        let shop = ShopProject::new();
        shop.remove("domain/shop/Cargo.toml");
        shop.put("domain/Cargo.toml", "[package]\nname = \"domain\"\n");
        shop.put("Cargo.toml", "[workspace]\n");
        let domains = shop
            .project()
            .domains_chosen(|crates| crates.pick(None).map(|only| vec![only]))
            .expect("the old layout keeps the alias");
        assert_eq!(domains.first().dependency_key(), "domain");
    }

    #[test]
    fn the_domains_chosen_are_read_in_the_order_chosen() {
        let shop = shared_and_billing();
        let domains = shop
            .project()
            .domains_chosen(|crates| {
                assert_eq!(crates.names().collect::<Vec<_>>(), ["billing", "shared"]);
                Ok(vec![
                    crates.get(1).expect("shared"),
                    crates.get(0).expect("billing"),
                ])
            })
            .expect("both crates");
        assert_eq!(domains.packages(), "domain_shared, domain_billing");
    }

    #[test]
    fn a_choice_of_no_domain_is_refused_listing_the_domains() {
        use fundamental::core::Error as _;

        let shop = shared_and_billing();
        let error = shop
            .project()
            .domains_chosen(|_crates| Ok(Vec::new()))
            .expect_err("none chosen");
        assert!(
            matches!(&error, CliError::NoDomainChosen { domains } if domains == "billing, shared"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_088");
        assert_eq!(error.http_status_code(), 400);
    }

    #[test]
    fn choosing_domains_opens_a_debug_span_naming_the_root_and_logs_no_refusal() {
        let shop = shared_and_billing();
        let (_error, logs) = logged(|| shop.project().domains_chosen(|_crates| Ok(Vec::new())));
        let opened = logs
            .lines()
            .find(|line| line.contains("domains_chosen{"))
            .unwrap_or_else(|| panic!("no domains_chosen span: {logs}"));
        assert!(opened.contains("DEBUG"), "{logs}");
        assert_span(
            opened,
            "domains_chosen",
            &[("root", &shop.project().root().display().to_string())],
        );
        assert!(!logs.contains("ERROR"), "{logs}");
    }

    #[test]
    fn a_choice_of_no_domain_is_logged_as_the_refusal() {
        let shop = shared_and_billing();
        let (_error, logs) = logged(|| shop.project().domains_chosen(|_crates| Ok(Vec::new())));
        assert!(logs.contains("no domain was chosen"), "{logs}");
        assert!(logs.contains("domains=\"billing, shared\""), "{logs}");
    }

    /// Both crates are listed and neither can be read, so reading one would fail as `CLI_011`:
    /// the refusal of the choice coming back shows that none was read.
    #[test]
    fn a_refused_choice_of_domains_reads_no_crate() {
        use fundamental::core::Error as _;

        let shop = shared_and_billing();
        for name in ["shared", "billing"] {
            shop.put(&format!("domain/{name}/Cargo.toml"), "[features]\n");
        }
        let error = shop
            .project()
            .domains_chosen(|crates| crates.pick(None).map(|only| vec![only]))
            .expect_err("several and none named");
        assert!(
            matches!(&error, CliError::AmbiguousDomainCrate { crates } if crates == "billing, shared"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_053");
    }

    #[test]
    fn a_chosen_domain_that_names_no_package_cannot_be_read() {
        use fundamental::core::Error as _;

        let shop = shared_and_billing();
        shop.put("domain/billing/Cargo.toml", "[features]\n");
        let error = shop
            .project()
            .domains_chosen(|crates| Ok(crates.iter().collect()))
            .expect_err("billing names no package");
        assert!(matches!(error, CliError::TomlParse { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_011");
    }

    #[test]
    fn an_apps_domain_is_the_project_crate_its_manifest_names() {
        let shop = ShopProject::new();
        let project = shop.project();
        let domain = app_domain(project, "www");
        assert_eq!(domain.dependency_key(), "domain_shop");
    }

    #[test]
    fn finding_an_apps_domain_is_a_span_naming_the_app() {
        let shop = ShopProject::new();
        let project = shop.project();
        let (_domain, logs) = logged(|| project.app_domains("www"));
        assert_span(&logs, "app_domains", &[("app", "\"www\"")]);
    }

    #[test]
    fn a_domain_crate_read_for_an_app_is_logged_with_its_key() {
        let shop = ShopProject::new();
        let project = shop.project();
        let (_domain, logs) = logged(|| project.app_domains("www"));
        assert!(logs.contains("key=\"domain_shop\""), "{logs}");
    }

    #[test]
    fn an_app_manifest_that_cannot_be_read_names_the_projects_only_domain() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.remove("apps/www/Cargo.toml");
        assert_eq!(app_domain(project, "www").dependency_key(), "domain_shop");
    }

    #[test]
    fn an_app_manifest_that_cannot_be_read_is_a_warning_carrying_the_io_error() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.remove("apps/www/Cargo.toml");
        let (_domain, logs) = logged(|| project.app_domains("www"));
        assert!(
            logs.contains("WARN")
                && logs.contains("app manifest unreadable")
                && logs.contains("Io {"),
            "{logs}"
        );
    }

    #[test]
    fn an_app_manifest_that_is_not_toml_names_the_projects_only_domain() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies\n");
        assert_eq!(app_domain(project, "www").dependency_key(), "domain_shop");
    }

    #[test]
    fn an_app_manifest_that_is_not_toml_is_a_warning_carrying_the_parse_error() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies\n");
        let (_domain, logs) = logged(|| project.app_domains("www"));
        assert!(
            logs.contains("WARN")
                && logs.contains("app manifest unreadable")
                && logs.contains("TomlSyntax {"),
            "{logs}"
        );
    }

    #[test]
    fn a_warning_about_an_app_manifest_names_its_path() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies\n");
        let (_domain, logs) = logged(|| project.app_domains("www"));
        let path = shop.path("apps/www/Cargo.toml");
        assert!(logs.contains(&format!("path={}", path.display())), "{logs}");
    }

    #[test]
    fn an_app_that_names_no_domain_gets_the_projects_only_domain_as_it_was_read() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies]\nserde = \"1\"\n");
        let only = project
            .domain_chosen(|crates| crates.pick(None))
            .expect("the only crate");
        assert_eq!(app_domain(project, "www"), only);
    }

    #[test]
    fn falling_back_to_the_only_domain_is_a_warning_naming_it_and_the_dependencies_seen() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies]\nserde = \"1\"\n");
        let (_domain, logs) = logged(|| project.app_domains("www"));
        assert!(
            logs.contains("WARN")
                && logs.contains("falling back to the only one")
                && logs.contains("only=\"shop\"")
                && logs.contains("dependencies=1"),
            "{logs}"
        );
    }

    #[test]
    fn an_app_in_a_project_with_several_domains_and_none_named_falls_back_to_domain() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies]\nserde = \"1\"\n");
        shop.put(
            "domain/billing/Cargo.toml",
            "[package]\nname = \"domain_billing\"\n",
        );
        assert_eq!(app_domain(project, "www"), DomainCrate::single());
    }

    #[test]
    fn falling_back_to_domain_is_a_warning_carrying_the_dependencies_seen() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies]\nserde = \"1\"\n");
        shop.put(
            "domain/billing/Cargo.toml",
            "[package]\nname = \"domain_billing\"\n",
        );
        let (_domain, logs) = logged(|| project.app_domains("www"));
        assert!(
            logs.contains("WARN")
                && logs.contains("to the single `domain`")
                && !logs.contains("only=")
                && logs.contains("dependencies=1"),
            "{logs}"
        );
    }

    #[test]
    fn an_app_in_a_project_with_no_domain_crate_falls_back_to_domain() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        assert_eq!(app_domain(&project, "www"), DomainCrate::single());
    }

    #[test]
    fn an_only_domain_that_cannot_be_read_is_named_after_its_directory() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("domain/shop/Cargo.toml", "[package\n");
        assert_eq!(app_domain(project, "www"), DomainCrate::unread("shop"));
    }

    #[test]
    fn a_domain_crate_that_cannot_be_read_is_a_warning_naming_it() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("domain/shop/Cargo.toml", "[package\n");
        let (_domain, logs) = logged(|| project.app_domains("www"));
        assert!(
            logs.contains("WARN")
                && logs.contains("unreadable domain crate; nothing is read from it")
                && logs.contains("domain=\"shop\""),
            "{logs}"
        );
    }

    #[test]
    fn an_only_domain_that_cannot_be_read_is_warned_about_once() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("domain/shop/Cargo.toml", "[package\n");
        let (_domain, logs) = logged(|| project.app_domains("www"));
        assert_eq!(logs.matches("unreadable domain crate").count(), 1, "{logs}");
    }

    #[test]
    fn an_only_domain_that_stands_in_for_an_app_is_read_once() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies]\nserde = \"1\"\n");
        let (_domain, logs) = logged(|| project.app_domains("www"));
        assert_eq!(
            logs.matches("read a domain crate of the project").count(),
            1,
            "{logs}"
        );
    }

    #[test]
    fn a_single_domain_crate_that_cannot_be_read_stays_the_single_domain() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        fs::create_dir_all(tmp.path().join("domain")).unwrap();
        fs::write(tmp.path().join("domain/Cargo.toml"), "[package\n").unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        assert_eq!(app_domain(&project, "www"), DomainCrate::single());
    }
}
