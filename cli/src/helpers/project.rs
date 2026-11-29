//! The [`Project`] handle: the root of the Fundamental project a command operates on.

use std::collections::BTreeSet;
use std::env;
use std::path::{Path, PathBuf};

use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::{CrateManifest, DomainCrate};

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
    /// [`CliError::NotInProject`] if no ancestor holds one, [`CliError::Io`] if the cwd cannot be read.
    #[instrument(err(Debug))]
    #[expect(clippy::cognitive_complexity, reason = "readability baseline")]
    pub(crate) fn discover() -> Result<Self, CliError> {
        let start = env::current_dir().map_err(|e| CliError::Io {
            path: ".".to_string(),
            reason: e.to_string(),
        })?;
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

    pub(crate) fn workspace_manifest_path(&self) -> PathBuf {
        self.root.join("Cargo.toml")
    }

    /// `apps/<app>`, whether or not it exists.
    pub(crate) fn app_dir(&self, app: &str) -> PathBuf {
        self.root.join("apps").join(app)
    }

    /// `domain/`, whether or not it exists: a crate itself, a directory of crates, or absent.
    pub(crate) fn domain_dir(&self) -> PathBuf {
        self.root.join("domain")
    }

    /// The project's domain crates, `domain/` or `domain/<name>/`, as `(name, directory)` sorted by name.
    pub(crate) fn domain_crates(&self) -> Vec<(String, PathBuf)> {
        let domain = self.domain_dir();
        if domain.join("Cargo.toml").is_file() {
            return vec![("domain".to_string(), domain)];
        }
        let Ok(entries) = std::fs::read_dir(&domain) else {
            debug!(domain = %domain.display(), "no domain directory");
            return Vec::new();
        };
        let mut crates: Vec<(String, PathBuf)> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.join("Cargo.toml").is_file())
            .filter_map(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| (n.to_string(), p.clone()))
            })
            .collect();
        crates.sort_by(|a, b| a.0.cmp(&b.0));
        crates
    }

    /// Resolve which domain crate a command writes into; several require `--domain`.
    ///
    /// # Errors
    /// As [`Self::pick_domain_crate`].
    pub(crate) fn resolve_domain_crate(&self, wanted: Option<&str>) -> Result<PathBuf, CliError> {
        self.pick_domain_crate(&self.domain_crates(), wanted)
    }

    /// The directory of the `wanted` crate among `crates` (a [`Self::domain_crates`] listing), or of the only one.
    ///
    /// # Errors
    /// [`CliError::NoDomainCrate`] when there is none, [`CliError::UnknownDomain`] when `wanted` names
    /// none of them, [`CliError::AmbiguousDomainCrate`] for several unnamed.
    pub(crate) fn pick_domain_crate(
        &self,
        crates: &[(String, PathBuf)],
        wanted: Option<&str>,
    ) -> Result<PathBuf, CliError> {
        debug!(
            wanted,
            domains = crates.len(),
            "picking the domain crate by name, or the only one"
        );
        let names = || {
            crates
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        match (wanted, crates) {
            (_, []) => Err(CliError::NoDomainCrate {
                domain: self.domain_dir().display().to_string(),
            }),
            (None, [(_, only)]) => Ok(only.clone()),
            (None, _) => Err(CliError::AmbiguousDomainCrate { crates: names() }),
            (Some(w), _) => crates
                .iter()
                .find(|(n, _)| n == w)
                .map(|(_, d)| d.clone())
                .ok_or_else(|| CliError::UnknownDomain {
                    name: w.to_string(),
                    crates: names(),
                }),
        }
    }

    /// The domain crate a command works on, read: `wanted`, or the only one the project has.
    ///
    /// # Errors
    /// What [`Self::resolve_domain_crate`] refuses, and [`CliError::Io`] or [`CliError::TomlParse`]
    /// when the crate's `Cargo.toml` cannot be read or names no package.
    #[instrument(skip(self), fields(root = %self.root.display()))]
    pub(crate) fn domain(&self, wanted: Option<&str>) -> Result<DomainCrate, CliError> {
        let dir = self.resolve_domain_crate(wanted)?;
        DomainCrate::read(&self.root, &dir)
    }

    /// The project's domain crate that the app's `Cargo.toml` depends on.
    ///
    /// When the manifest cannot be read or names none of the project's domain crates, the
    /// project's only domain crate stands in, so a hint names a crate that exists; a project
    /// with none or several falls back to the single `domain`, never read. Each fallback is a
    /// warning carrying what chose it. Every domain crate is read at most once.
    #[instrument(skip(self), fields(root = %self.root.display()))]
    pub(crate) fn app_domain(&self, app: &str) -> DomainCrate {
        let named = self.app_dependency_names(app);
        let crates = self.domain_crates();
        let mut read = Vec::with_capacity(crates.len());
        for (name, dir) in &crates {
            match self.read_domain(name, dir) {
                Some(domain) if named.contains(domain.dependency_key()) => return domain,
                unnamed => read.push((name.as_str(), dir.as_path(), unnamed)),
            }
        }
        self.unnamed_domain(read, named.len())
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

    /// The names the app's `Cargo.toml` gives its dependencies; none, with a warning, when it cannot be read.
    #[instrument(skip(self))]
    fn app_dependency_names(&self, app: &str) -> BTreeSet<String> {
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

    /// The apps that declare a migration binary (`<app>-migrate`, or `migrate`), sorted.
    pub(crate) fn apps_with_migrator(&self) -> Vec<String> {
        self.apps_matching(|dir| {
            dir.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|app| super::resolve_app_bin(self, app, "migrate").is_ok())
        })
    }

    fn apps_matching(&self, predicate: impl Fn(&Path) -> bool) -> Vec<String> {
        let apps_dir = self.root.join("apps");
        let Ok(entries) = std::fs::read_dir(&apps_dir) else {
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

/// The one item of `crates`; none when there are no crates or several.
fn only_crate<T>(crates: Vec<T>) -> Option<T> {
    <[T; 1]>::try_from(crates).ok().map(|[only]| only)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::{ShopProject, logged};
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
    fn domain_crates_reads_the_single_crate_shape() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        assert!(project.domain_crates().is_empty());

        fs::create_dir_all(tmp.path().join("domain")).unwrap();
        fs::write(tmp.path().join("domain/Cargo.toml"), "[package]\n").unwrap();
        assert_eq!(
            project.domain_crates(),
            vec![("domain".to_string(), tmp.path().join("domain"))]
        );
        assert_eq!(
            project.resolve_domain_crate(None).unwrap(),
            tmp.path().join("domain")
        );
    }

    #[test]
    fn domain_crates_reads_the_many_crate_shape_and_asks_which() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        for name in ["layer0", "layer1", "shared"] {
            fs::create_dir_all(tmp.path().join("domain").join(name)).unwrap();
            fs::write(
                tmp.path().join("domain").join(name).join("Cargo.toml"),
                "[package]\n",
            )
            .unwrap();
        }
        let found: Vec<String> = project
            .domain_crates()
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert_eq!(found, ["layer0", "layer1", "shared"]);

        assert!(project.resolve_domain_crate(None).is_err());
        assert_eq!(
            project.resolve_domain_crate(Some("layer1")).unwrap(),
            tmp.path().join("domain/layer1")
        );
    }

    #[test]
    fn resolve_domain_crate_refuses_a_name_that_is_no_domain() {
        use fundamental::core::Error as _;

        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        fs::create_dir_all(tmp.path().join("domain")).unwrap();
        fs::write(tmp.path().join("domain/Cargo.toml"), "[package]\n").unwrap();

        let err = project.resolve_domain_crate(Some("typo")).unwrap_err();
        assert!(
            matches!(&err, CliError::UnknownDomain { name, crates } if name == "typo" && crates == "domain")
        );
        assert_eq!(err.error_code(), "CLI_087");
        assert!(!err.to_string().contains("several"), "{err}");
    }

    #[test]
    fn resolve_domain_crate_refuses_when_there_is_none() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        assert!(project.resolve_domain_crate(None).is_err());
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
        let domain = project.domain(None).expect("the only crate");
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
        let error = project.domain(None).expect_err("no domain crate");
        assert!(matches!(error, CliError::NoDomainCrate { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_052");
    }

    #[test]
    fn a_domain_crate_that_names_no_package_cannot_be_read() {
        use fundamental::core::Error as _;

        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("domain/shop/Cargo.toml", "[features]\n");
        let error = project.domain(None).expect_err("no package name");
        assert!(matches!(error, CliError::TomlParse { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_011");
    }

    #[test]
    fn reading_the_domain_crate_is_a_span_naming_what_was_asked_for() {
        let shop = ShopProject::new();
        let project = shop.project();
        let (_domain, logs) = logged(|| project.domain(Some("shop")));
        assert!(logs.contains("domain{wanted=Some(\"shop\")"), "{logs}");
    }

    #[test]
    fn an_apps_domain_is_the_project_crate_its_manifest_names() {
        let shop = ShopProject::new();
        let project = shop.project();
        let domain = project.app_domain("www");
        assert_eq!(domain.dependency_key(), "domain_shop");
    }

    #[test]
    fn finding_an_apps_domain_is_a_span_naming_the_app() {
        let shop = ShopProject::new();
        let project = shop.project();
        let (_domain, logs) = logged(|| project.app_domain("www"));
        assert!(logs.contains("app_domain{app=\"www\""), "{logs}");
    }

    #[test]
    fn a_domain_crate_read_for_an_app_is_logged_with_its_key() {
        let shop = ShopProject::new();
        let project = shop.project();
        let (_domain, logs) = logged(|| project.app_domain("www"));
        assert!(logs.contains("key=\"domain_shop\""), "{logs}");
    }

    #[test]
    fn an_app_manifest_that_cannot_be_read_names_the_projects_only_domain() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.remove("apps/www/Cargo.toml");
        assert_eq!(project.app_domain("www").dependency_key(), "domain_shop");
    }

    #[test]
    fn an_app_manifest_that_cannot_be_read_is_a_warning_carrying_the_io_error() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.remove("apps/www/Cargo.toml");
        let (_domain, logs) = logged(|| project.app_domain("www"));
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
        assert_eq!(project.app_domain("www").dependency_key(), "domain_shop");
    }

    #[test]
    fn an_app_manifest_that_is_not_toml_is_a_warning_carrying_the_parse_error() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies\n");
        let (_domain, logs) = logged(|| project.app_domain("www"));
        assert!(
            logs.contains("WARN")
                && logs.contains("app manifest unreadable")
                && logs.contains("TomlParse {"),
            "{logs}"
        );
    }

    #[test]
    fn a_warning_about_an_app_manifest_names_its_path() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies\n");
        let (_domain, logs) = logged(|| project.app_domain("www"));
        let path = shop.path("apps/www/Cargo.toml");
        assert!(logs.contains(&format!("path={}", path.display())), "{logs}");
    }

    #[test]
    fn an_app_that_names_no_domain_gets_the_projects_only_domain_as_it_was_read() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies]\nserde = \"1\"\n");
        let only = project.domain(None).expect("the only crate");
        assert_eq!(project.app_domain("www"), only);
    }

    #[test]
    fn falling_back_to_the_only_domain_is_a_warning_naming_it_and_the_dependencies_seen() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies]\nserde = \"1\"\n");
        let (_domain, logs) = logged(|| project.app_domain("www"));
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
        assert_eq!(project.app_domain("www"), DomainCrate::single());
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
        let (_domain, logs) = logged(|| project.app_domain("www"));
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
        assert_eq!(project.app_domain("www"), DomainCrate::single());
    }

    #[test]
    fn an_only_domain_that_cannot_be_read_is_named_after_its_directory() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("domain/shop/Cargo.toml", "[package\n");
        assert_eq!(project.app_domain("www"), DomainCrate::unread("shop"));
    }

    #[test]
    fn a_domain_crate_that_cannot_be_read_is_a_warning_naming_it() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("domain/shop/Cargo.toml", "[package\n");
        let (_domain, logs) = logged(|| project.app_domain("www"));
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
        let (_domain, logs) = logged(|| project.app_domain("www"));
        assert_eq!(logs.matches("unreadable domain crate").count(), 1, "{logs}");
    }

    #[test]
    fn an_only_domain_that_stands_in_for_an_app_is_read_once() {
        let shop = ShopProject::new();
        let project = shop.project();
        shop.put("apps/www/Cargo.toml", "[dependencies]\nserde = \"1\"\n");
        let (_domain, logs) = logged(|| project.app_domain("www"));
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
        assert_eq!(project.app_domain("www"), DomainCrate::single());
    }
}
