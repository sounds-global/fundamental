//! The [`Project`] handle: the root of the Fundamental project a command operates on.

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::fs::{DirEntry, read_dir};
use std::io::{Error as IoError, ErrorKind};
use std::path::{Path, PathBuf};

use tracing::{debug, instrument, warn};

use super::{DomainEntry, DomainListing};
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

    /// The project's domain crates: `domain/` itself, or each `domain/<name>/`.
    ///
    /// A listing is never an error: what cannot be read is left out and logged with its cause, a
    /// missing `domain/` at `debug` and every other failure at `warn`.
    #[instrument(skip(self), fields(root = %self.root.display()))]
    pub(crate) fn domain_crates(&self) -> DomainListing {
        let domain = self.domain_dir();
        if domain.join("Cargo.toml").is_file() {
            return single_crate_listing(domain);
        }
        let crates = match read_dir(&domain) {
            Ok(entries) => entries
                .filter_map(|entry| listed_domain(&domain, entry))
                .collect(),
            Err(cause) => {
                log_unlisted_domain_dir(&domain, &cause);
                Vec::new()
            }
        };
        DomainListing::new(domain, crates)
    }

    /// The domain crate a command works on, read: `wanted`, or the only one the project has.
    ///
    /// # Errors
    /// What [`DomainListing::pick`] refuses, and [`CliError::Io`] or [`CliError::TomlParse`]
    /// when the crate's `Cargo.toml` cannot be read or names no package.
    #[instrument(skip(self), fields(root = %self.root.display()))]
    pub(crate) fn domain(&self, wanted: Option<&str>) -> Result<DomainCrate, CliError> {
        let crates = self.domain_crates();
        let entry = crates.pick(wanted)?;
        DomainCrate::read(&self.root, entry.dir())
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
        for entry in crates.iter() {
            match self.read_domain(entry.name(), entry.dir()) {
                Some(domain) if named.contains(domain.dependency_key()) => return domain,
                unnamed => read.push((entry.name(), entry.dir(), unnamed)),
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

/// The one item of `crates`; none when there are no crates or several.
fn only_crate<T>(crates: Vec<T>) -> Option<T> {
    <[T; 1]>::try_from(crates).ok().map(|[only]| only)
}

/// The listing of the single-crate shape: `domain/` is itself the one domain crate.
fn single_crate_listing(domain: PathBuf) -> DomainListing {
    debug!(domain = %domain.display(), "domain/ is itself the one domain crate");
    let only = DomainEntry::new("domain", domain.clone());
    DomainListing::new(domain, vec![only])
}

/// Logs why `domain/` lists no crate: missing at `debug`, any other failure at `warn`.
fn log_unlisted_domain_dir(domain: &Path, cause: &IoError) {
    if cause.kind() == ErrorKind::NotFound {
        log_missing_domain_dir(domain, cause);
    } else {
        log_unreadable_domain_dir(domain, cause);
    }
}

fn log_missing_domain_dir(domain: &Path, cause: &IoError) {
    debug!(domain = %domain.display(), %cause, "no domain directory");
}

fn log_unreadable_domain_dir(domain: &Path, cause: &IoError) {
    warn!(
        domain = %domain.display(),
        %cause,
        "the domain directory cannot be read: listing no domain"
    );
}

/// The domain crate one entry of `domain/` is, or `None` with the reason it is left out logged.
fn listed_domain(domain: &Path, entry: Result<DirEntry, IoError>) -> Option<DomainEntry> {
    let path = readable_entry(domain, entry)?;
    if !holds_a_crate(&path) {
        return None;
    }
    let name = utf8_dir_name(&path)?;
    Some(DomainEntry::new(name, path))
}

/// The path of an entry of `domain/`, or `None` with the read failure logged.
fn readable_entry(domain: &Path, entry: Result<DirEntry, IoError>) -> Option<PathBuf> {
    match entry {
        Ok(entry) => Some(entry.path()),
        Err(cause) => {
            warn!(
                domain = %domain.display(),
                %cause,
                "left out an entry of the domain directory that cannot be read"
            );
            None
        }
    }
}

/// Whether `path` holds a `Cargo.toml`, logging the path that does not.
fn holds_a_crate(path: &Path) -> bool {
    let is_crate = path.join("Cargo.toml").is_file();
    if !is_crate {
        debug!(path = %path.display(), "left out: no Cargo.toml, so not a domain crate");
    }
    is_crate
}

/// The directory name of the crate at `path`, or `None` with the path logged when it is not UTF-8.
fn utf8_dir_name(path: &Path) -> Option<String> {
    let name = path.file_name().and_then(OsStr::to_str);
    if name.is_none() {
        warn!(
            path = %path.display(),
            "left out a domain crate whose directory name is not UTF-8, so `--domain` cannot name it"
        );
    }
    name.map(str::to_string)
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

    /// A project whose `domain/` holds one crate for each name.
    fn project_with_domains(names: &[&str]) -> (TempDir, Project) {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        for name in names {
            let dir = tmp.path().join("domain").join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("Cargo.toml"), "[package]\n").unwrap();
        }
        let project = Project::discover_from(tmp.path()).unwrap();
        (tmp, project)
    }

    #[test]
    fn domain_crates_is_empty_without_a_domain_directory() {
        let (_tmp, project) = project_with_domains(&[]);
        assert_eq!(project.domain_crates().len(), 0);
    }

    #[test]
    fn domain_crates_logs_a_missing_domain_directory_without_a_warning() {
        let (_tmp, project) = project_with_domains(&[]);
        let ((), text) = logged(|| {
            project.domain_crates();
        });
        assert!(text.contains("no domain directory"), "{text}");
        assert!(!text.contains("WARN"), "{text}");
    }

    #[test]
    fn domain_crates_reads_the_single_crate_shape() {
        let (tmp, project) = project_with_domains(&[]);
        fs::create_dir_all(tmp.path().join("domain")).unwrap();
        fs::write(tmp.path().join("domain/Cargo.toml"), "[package]\n").unwrap();
        let crates = project.domain_crates();
        assert_eq!(
            crates.pick(None).unwrap(),
            &DomainEntry::new("domain", tmp.path().join("domain"))
        );
    }

    #[test]
    fn domain_crates_reads_the_many_crate_shape_sorted_by_name() {
        let (_tmp, project) = project_with_domains(&["shared", "layer1", "layer0"]);
        let crates = project.domain_crates();
        assert_eq!(
            crates.names().collect::<Vec<_>>(),
            ["layer0", "layer1", "shared"]
        );
    }

    #[test]
    fn domain_crates_gives_each_crate_its_directory() {
        let (tmp, project) = project_with_domains(&["layer0", "layer1"]);
        let crates = project.domain_crates();
        assert_eq!(
            crates.pick(Some("layer1")).unwrap().dir(),
            tmp.path().join("domain/layer1")
        );
    }

    #[test]
    fn domain_crates_leaves_out_a_directory_without_a_cargo_toml() {
        let (tmp, project) = project_with_domains(&["shared"]);
        fs::create_dir_all(tmp.path().join("domain/not_a_crate")).unwrap();
        let crates = project.domain_crates();
        assert_eq!(crates.names().collect::<Vec<_>>(), ["shared"]);
    }

    #[test]
    fn domain_crates_logs_the_directory_it_leaves_out_for_having_no_cargo_toml() {
        let (tmp, project) = project_with_domains(&["shared"]);
        let left_out = tmp.path().join("domain/not_a_crate");
        fs::create_dir_all(&left_out).unwrap();
        let ((), text) = logged(|| {
            project.domain_crates();
        });
        assert!(text.contains("left out: no Cargo.toml"), "{text}");
        assert!(
            text.contains(&format!("path={}", left_out.display())),
            "{text}"
        );
    }

    #[test]
    fn domain_crates_lists_no_domain_when_the_directory_cannot_be_read() {
        let (tmp, project) = project_with_domains(&[]);
        fs::write(tmp.path().join("domain"), "a file, not a directory").unwrap();
        assert_eq!(project.domain_crates().len(), 0);
    }

    #[test]
    fn domain_crates_warns_with_the_cause_when_the_directory_cannot_be_read() {
        let (tmp, project) = project_with_domains(&[]);
        let domain = tmp.path().join("domain");
        fs::write(&domain, "a file, not a directory").unwrap();
        let ((), text) = logged(|| {
            project.domain_crates();
        });
        assert!(text.contains("WARN"), "{text}");
        assert!(
            text.contains("the domain directory cannot be read"),
            "{text}"
        );
        assert!(text.contains("cause="), "{text}");
        assert!(
            text.contains(&format!("domain={}", domain.display())),
            "{text}"
        );
        assert!(!text.contains("no domain directory"), "{text}");
    }

    #[test]
    fn domain_crates_spans_the_project_root() {
        let (tmp, project) = project_with_domains(&["shared"]);
        let ((), text) = logged(|| {
            project.domain_crates();
        });
        assert!(text.contains("domain_crates{"), "{text}");
        assert!(
            text.contains(&format!("root={}", tmp.path().display())),
            "{text}"
        );
    }

    #[test]
    fn an_unreadable_entry_of_the_domain_directory_is_left_out() {
        let failed = Err(IoError::other("entry went away"));
        assert_eq!(listed_domain(Path::new("/p/domain"), failed), None);
    }

    #[test]
    fn an_unreadable_entry_of_the_domain_directory_is_warned_with_its_cause() {
        let ((), text) = logged(|| {
            listed_domain(
                Path::new("/p/domain"),
                Err(IoError::other("entry went away")),
            );
        });
        assert!(text.contains("WARN"), "{text}");
        assert!(text.contains("cannot be read"), "{text}");
        assert!(text.contains("cause=entry went away"), "{text}");
        assert!(text.contains("domain=/p/domain"), "{text}");
    }

    /// A project with the domain `shared` and one whose directory name is not UTF-8.
    #[cfg(target_os = "linux")]
    fn project_with_a_non_utf8_domain() -> (TempDir, Project) {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let (tmp, project) = project_with_domains(&["shared"]);
        let dir = tmp
            .path()
            .join("domain")
            .join(OsString::from_vec(vec![b'b', 0xff, b'd']));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Cargo.toml"), "[package]\n").unwrap();
        (tmp, project)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn domain_crates_leaves_out_a_crate_whose_directory_name_is_not_utf8() {
        let (_tmp, project) = project_with_a_non_utf8_domain();
        let crates = project.domain_crates();
        assert_eq!(crates.names().collect::<Vec<_>>(), ["shared"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn domain_crates_warns_of_a_crate_whose_directory_name_is_not_utf8() {
        let (_tmp, project) = project_with_a_non_utf8_domain();
        let ((), text) = logged(|| {
            project.domain_crates();
        });
        assert!(text.contains("WARN"), "{text}");
        assert!(text.contains("directory name is not UTF-8"), "{text}");
        assert!(text.contains("path="), "{text}");
    }

    #[test]
    fn domain_crates_of_a_project_without_one_names_its_domain_directory() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(MARKER), "[project]\n").unwrap();
        let project = Project::discover_from(tmp.path()).unwrap();
        let err = project.domain_crates().pick(None).unwrap_err();
        let expected = tmp.path().join("domain").display().to_string();
        assert!(matches!(&err, CliError::NoDomainCrate { domain } if *domain == expected));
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
