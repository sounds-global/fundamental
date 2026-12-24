//! [`DomainCrate`]: a domain crate an app depends on, wherever it lives.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use toml_edit::{Array, InlineTable, Value};
use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::{CrateManifest, DomainName, WorkspaceManifest, sanitize_crate_name};

/// The directory under the workspace root that holds the domain crates, or is the single one.
const DIR: &str = "domain";

/// The key a member's `[dependencies]` gives a domain crate it depends on by path.
const ALIAS: &str = "domain";

/// The package name of the single crate at `domain/`.
const SINGLE_PACKAGE: &str = "domain";

/// What the package name of a crate at `domain/<name>/` puts before `<name>`.
const PACKAGE_PREFIX: &str = "domain_";

/// A domain crate a generated app depends on: `domain/<name>/`, or the single crate at `domain/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DomainCrate {
    package: String,
    /// Relative to the workspace root, with `/` separators.
    dir: String,
    form: DependencyForm,
}

impl DomainCrate {
    /// The crate `fun new` scaffolds at `domain/<name>/` as the package `domain_<name>`.
    pub(crate) fn scaffolded(name: &DomainName) -> Self {
        let name = name.as_str();
        Self {
            package: format!("{PACKAGE_PREFIX}{name}"),
            dir: format!("{DIR}/{name}"),
            form: DependencyForm::Workspace,
        }
    }

    /// The crate `fun new` scaffolds for the domain `name`, for a test that needs one.
    ///
    /// # Panics
    /// If `name` is not a domain name.
    #[cfg(test)]
    pub(crate) fn scaffolded_as(name: &str) -> Self {
        Self::scaffolded(&DomainName::parse(name).expect("a valid domain name"))
    }

    /// The single crate at `domain/`, as a project created before `domain/<name>/` has it.
    pub(crate) fn single() -> Self {
        Self {
            package: SINGLE_PACKAGE.to_owned(),
            dir: DIR.to_owned(),
            form: DependencyForm::Alias,
        }
    }

    /// The crate at `domain/<name>/` whose manifest could not be read, named as `fun new` would name it.
    pub(crate) fn unread(name: &str) -> Self {
        Self {
            package: format!("{PACKAGE_PREFIX}{name}"),
            dir: format!("{DIR}/{name}"),
            form: DependencyForm::Workspace,
        }
    }

    /// Reads the crate at `dir`, a directory under the workspace `root`.
    ///
    /// It is a workspace dependency when the root manifest declares its package under
    /// `[workspace.dependencies]`, and the path dependency `domain` otherwise.
    ///
    /// # Errors
    /// [`CliError::FileIo`] or [`CliError::TomlSyntax`] when its `Cargo.toml` cannot be read or is
    /// not valid TOML, and [`CliError::TomlParse`] when it names no package.
    #[instrument(fields(root = %root.display(), dir = %dir.display()))]
    pub(crate) fn read(root: &Path, dir: &Path) -> Result<Self, CliError> {
        let path = dir.join("Cargo.toml");
        let manifest = CrateManifest::load(&path)?;
        let package = package_of(&manifest, &path)?;
        let form = DependencyForm::of(root, &package);
        Ok(Self {
            package,
            dir: relative_dir(root, dir),
            form,
        })
    }

    /// Its directory relative to the workspace root, with `/` separators.
    pub(crate) fn dir(&self) -> &str {
        &self.dir
    }

    /// Its directory under the workspace `root`.
    pub(crate) fn dir_under(&self, root: &Path) -> PathBuf {
        root.join(&self.dir)
    }

    /// Whether its `Cargo.toml` is on disk under the workspace `root`, so a command can edit it.
    pub(crate) fn has_manifest_under(&self, root: &Path) -> bool {
        self.dir_under(root).join("Cargo.toml").is_file()
    }

    /// Its package name, as its own `Cargo.toml` declares it.
    pub(crate) fn package(&self) -> &str {
        &self.package
    }

    /// The key a member's `[dependencies]` names it by, which also prefixes its features (`<key>/server`).
    pub(crate) fn dependency_key(&self) -> &str {
        match self.form {
            DependencyForm::Workspace => &self.package,
            DependencyForm::Alias => ALIAS,
        }
    }

    /// Whether a member depends on it under its own package name, through the root manifest's
    /// `[workspace.dependencies]`, and not by path under the alias `domain`.
    pub(crate) fn is_workspace_dependency(&self) -> bool {
        self.form == DependencyForm::Workspace
    }

    /// Whether it is the single crate at `domain/`: the old layout, whose apps keep the alias
    /// `domain`.
    pub(crate) fn is_single(&self) -> bool {
        self.dir == DIR
    }

    /// The name Rust code in a member calls it by: the dependency key as an identifier.
    pub(crate) fn crate_name(&self) -> String {
        sanitize_crate_name(self.dependency_key())
    }

    /// The domain's own name, which its package carries after `domain_`: `shared` for the package
    /// `domain_shared`, whether a member calls it by that package or by the alias `domain`;
    /// `domain` for the single crate.
    pub(crate) fn own_name(&self) -> &str {
        self.package
            .strip_prefix(PACKAGE_PREFIX)
            .unwrap_or(&self.package)
    }

    /// Its line in the root manifest's `[workspace.dependencies]`.
    pub(crate) fn workspace_dependency(&self) -> String {
        format!("{} = {{ path = \"{}\" }}", self.package, self.dir)
    }

    /// Its `[dependencies]` line in a crate `depth` directories below the workspace root.
    pub(crate) fn dependency(&self, depth: usize, features: &[&str]) -> String {
        format!(
            "{} = {}",
            self.dependency_key(),
            self.dependency_entry(depth, features)
        )
    }

    /// The inline table of its `[dependencies]` line in a crate `depth` directories below the
    /// workspace root, keyed by [`Self::dependency_key`]: `{ workspace = true }` through the
    /// workspace, else `{ package = "…", path = "…" }` by path under the alias, with `features`
    /// when there are any.
    pub(crate) fn dependency_entry(&self, depth: usize, features: &[&str]) -> InlineTable {
        let mut entry = InlineTable::new();
        match self.form {
            DependencyForm::Workspace => {
                entry.insert("workspace", Value::from(true));
            }
            DependencyForm::Alias => {
                if self.package != ALIAS {
                    entry.insert("package", Value::from(self.package.as_str()));
                }
                let path = format!("{}{}", "../".repeat(depth), self.dir);
                entry.insert("path", Value::from(path));
            }
        }
        if !features.is_empty() {
            entry.insert(
                "features",
                Value::Array(features.iter().copied().collect::<Array>()),
            );
        }
        entry
    }
}

/// The form a member crate's manifest gives its dependency on the domain crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DependencyForm {
    /// Under the domain's own package name, through `[workspace.dependencies]`.
    Workspace,
    /// Under the fixed alias `domain`, by path: the single layout, or a workspace that does not declare it.
    Alias,
}

impl DependencyForm {
    /// The form for `package` under the workspace `root`: through the workspace when the root
    /// manifest declares it, by path otherwise.
    fn of(root: &Path, package: &str) -> Self {
        let form = if workspace_declares(root, package) {
            Self::Workspace
        } else {
            Self::Alias
        };
        debug!(
            package,
            ?form,
            "chose how a member depends on the domain crate"
        );
        form
    }
}

/// The package the `manifest` read at `path` names.
///
/// # Errors
/// [`CliError::TomlParse`] when it has no `[package] name`.
#[instrument(skip(manifest), fields(path = %path.display()))]
fn package_of(manifest: &CrateManifest, path: &Path) -> Result<String, CliError> {
    manifest
        .package_name()
        .map(str::to_owned)
        .ok_or_else(|| CliError::TomlParse {
            path: path.display().to_string(),
            reason: "no [package] name".to_owned(),
        })
}

/// `dir` relative to the workspace `root`, with `/` separators.
///
/// `dir` itself, with a warning, when it is not under `root`; a part that is not UTF-8 is spelled
/// with replacement characters, with a warning too.
#[instrument(fields(root = %root.display(), dir = %dir.display()))]
fn relative_dir(root: &Path, dir: &Path) -> String {
    let relative = dir.strip_prefix(root).unwrap_or_else(|_| {
        warn!("domain crate outside the workspace root; its whole path is kept");
        dir
    });
    relative
        .components()
        .map(|part| utf8_part(part.as_os_str()))
        .collect::<Vec<_>>()
        .join("/")
}

/// One part of a path as text; one that is not UTF-8 is logged and spelled with replacement characters.
fn utf8_part(part: &OsStr) -> String {
    part.to_str().map_or_else(
        || {
            let spelled = part.to_string_lossy().into_owned();
            warn!(
                part = spelled,
                "path part is not UTF-8; spelled with replacement characters"
            );
            spelled
        },
        str::to_owned,
    )
}

/// Whether the root manifest's `[workspace.dependencies]` declares `package`.
///
/// A root manifest that cannot be read or parsed declares nothing: the caller then writes the
/// path dependency, which needs no workspace table.
#[instrument(skip_all, fields(root = %root.display(), package = package))]
fn workspace_declares(root: &Path, package: &str) -> bool {
    WorkspaceManifest::load(root)
        .inspect_err(|error| {
            warn!(path = %WorkspaceManifest::path_in(root).display(), ?error, "workspace manifest unreadable; depending on the domain by path");
        })
        .is_ok_and(|manifest| manifest.declares_workspace_dependency(package))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::helpers::{assert_span, logged};

    const SHARED: &str = "[package]\nname = \"domain_shared\"\n[features]\nserver = []\n";

    #[test]
    fn a_crate_with_its_manifest_on_disk_has_one() {
        let root = TempDir::new().unwrap();
        crate_at(root.path(), "domain/shared", SHARED);
        assert!(DomainCrate::scaffolded_as("shared").has_manifest_under(root.path()));
    }

    #[test]
    fn a_crate_with_no_manifest_on_disk_has_none() {
        let root = TempDir::new().unwrap();
        assert!(!DomainCrate::scaffolded_as("shared").has_manifest_under(root.path()));
    }

    fn crate_at(root: &Path, dir: &str, manifest: &str) -> PathBuf {
        let path = root.join(dir);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("Cargo.toml"), manifest).unwrap();
        path
    }

    fn scaffolded(name: &str) -> DomainCrate {
        DomainCrate::scaffolded_as(name)
    }

    /// The crate read at `dir`, with everything logged while reading it.
    fn read_logged(root: &Path, dir: &Path) -> (DomainCrate, String) {
        let (domain, logs) = logged(|| DomainCrate::read(root, dir));
        (domain.expect("read"), logs)
    }

    #[test]
    fn the_scaffolded_crate_is_a_workspace_dependency() {
        assert!(scaffolded("acme").is_workspace_dependency());
    }

    #[test]
    fn the_single_crate_is_no_workspace_dependency() {
        assert!(!DomainCrate::single().is_workspace_dependency());
    }

    #[test]
    fn the_crate_at_domain_is_the_single_one() {
        assert!(DomainCrate::single().is_single());
    }

    #[test]
    fn a_crate_read_at_domain_is_the_single_one() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain", "[package]\nname = \"domain\"\n");
        let domain = DomainCrate::read(root.path(), &dir).expect("read");
        assert!(domain.is_single());
    }

    #[test]
    fn a_crate_under_domain_is_not_the_single_one() {
        assert!(!scaffolded("acme").is_single());
        assert!(!DomainCrate::unread("acme").is_single());
    }

    #[test]
    fn a_crate_the_workspace_does_not_declare_is_no_workspace_dependency() {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join("Cargo.toml"), "[workspace]\n").unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let domain = DomainCrate::read(root.path(), &dir).expect("read");
        assert!(!domain.is_workspace_dependency());
    }

    #[test]
    fn the_scaffolded_crate_lives_at_domain_name_as_the_package_domain_name() {
        let domain = scaffolded("acme");
        assert_eq!(
            (domain.dir(), domain.package()),
            ("domain/acme", "domain_acme")
        );
    }

    #[test]
    fn the_scaffolded_crate_is_called_by_its_package_name() {
        assert_eq!(scaffolded("acme").crate_name(), "domain_acme");
    }

    #[test]
    fn the_scaffolded_crate_is_named_without_its_package_prefix() {
        assert_eq!(scaffolded("acme").own_name(), "acme");
    }

    #[test]
    fn the_single_crate_is_named_domain() {
        assert_eq!(DomainCrate::single().own_name(), "domain");
    }

    #[test]
    fn a_split_domain_the_workspace_does_not_declare_is_named_by_its_package() {
        assert_eq!(undeclared_read().own_name(), "shared");
    }

    #[test]
    fn the_scaffolded_crate_is_declared_as_a_workspace_dependency() {
        assert_eq!(
            scaffolded("acme").workspace_dependency(),
            "domain_acme = { path = \"domain/acme\" }"
        );
    }

    #[test]
    fn a_member_depends_on_the_scaffolded_crate_through_the_workspace() {
        assert_eq!(
            scaffolded("acme").dependency(3, &[]),
            "domain_acme = { workspace = true }"
        );
    }

    #[test]
    fn a_member_asks_the_scaffolded_crate_for_features_on_its_workspace_dependency() {
        assert_eq!(
            scaffolded("acme").dependency(2, &["server"]),
            "domain_acme = { workspace = true, features = [\"server\"] }"
        );
    }

    #[test]
    fn an_unread_crate_is_called_by_the_package_its_directory_implies() {
        assert_eq!(DomainCrate::unread("shop").dependency_key(), "domain_shop");
    }

    #[test]
    fn an_unread_crate_lives_at_its_directory_under_domain() {
        assert_eq!(DomainCrate::unread("shop").dir(), "domain/shop");
    }

    /// The crate of a single-layout project, read at `domain/`.
    fn single_read() -> DomainCrate {
        let root = TempDir::new().unwrap();
        fs::write(
            root.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"domain\"]\n",
        )
        .unwrap();
        let dir = crate_at(
            root.path(),
            "domain",
            "[package]\nname = \"domain\"\n[features]\nserver = []\n",
        );
        DomainCrate::read(root.path(), &dir).unwrap()
    }

    #[test]
    fn the_single_crate_at_domain_is_called_domain_in_rust_code() {
        assert_eq!(single_read().crate_name(), "domain");
    }

    #[test]
    fn the_single_crate_at_domain_keeps_its_alias_as_the_dependency_key() {
        assert_eq!(single_read().dependency_key(), "domain");
    }

    #[test]
    fn the_single_crate_at_domain_is_depended_on_by_its_path() {
        assert_eq!(
            single_read().dependency(2, &["server"]),
            "domain = { path = \"../../domain\", features = [\"server\"] }"
        );
    }

    #[test]
    fn the_path_to_the_single_crate_climbs_as_deep_as_the_member_lies() {
        assert_eq!(
            single_read().dependency(3, &[]),
            "domain = { path = \"../../../domain\" }"
        );
    }

    /// `domain/shared`, read in a workspace that declares it as a workspace dependency.
    fn declared_read() -> DomainCrate {
        let root = TempDir::new().unwrap();
        fs::write(
            root.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"domain/shared\"]\n\n[workspace.dependencies]\n\
             domain_shared = { path = \"domain/shared\" }\n",
        )
        .unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        DomainCrate::read(root.path(), &dir).unwrap()
    }

    #[test]
    fn a_domain_the_workspace_declares_is_called_by_its_own_name_in_rust_code() {
        assert_eq!(declared_read().crate_name(), "domain_shared");
    }

    #[test]
    fn a_domain_the_workspace_declares_is_depended_on_through_the_workspace() {
        assert_eq!(
            declared_read().dependency(2, &["server"]),
            "domain_shared = { workspace = true, features = [\"server\"] }"
        );
    }

    /// `domain/shared`, read in a workspace whose root manifest does not declare it.
    fn undeclared_read() -> DomainCrate {
        let root = TempDir::new().unwrap();
        fs::write(
            root.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"domain/*\"]\n",
        )
        .unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        DomainCrate::read(root.path(), &dir).unwrap()
    }

    #[test]
    fn a_split_domain_the_workspace_does_not_declare_is_called_domain_in_rust_code() {
        assert_eq!(undeclared_read().crate_name(), "domain");
    }

    #[test]
    fn a_split_domain_the_workspace_does_not_declare_is_depended_on_by_path() {
        assert_eq!(
            undeclared_read().dependency(2, &["server"]),
            "domain = { package = \"domain_shared\", path = \"../../domain/shared\", features = [\"server\"] }"
        );
    }

    #[test]
    fn a_read_crate_lies_under_the_workspace_root_at_its_relative_directory() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (domain, _logs) = read_logged(root.path(), &dir);
        assert_eq!(domain.dir_under(root.path()), dir);
    }

    #[test]
    fn a_directory_under_the_root_is_spelled_relative_to_it() {
        let dir = relative_dir(Path::new("/work"), Path::new("/work/domain/shop"));
        assert_eq!(dir, "domain/shop");
    }

    #[test]
    fn a_directory_under_the_root_is_no_warning() {
        let (_dir, logs) =
            logged(|| relative_dir(Path::new("/work"), Path::new("/work/domain/shop")));
        assert!(!logs.contains("WARN"), "{logs}");
    }

    #[test]
    fn a_directory_outside_the_root_keeps_its_whole_path() {
        let (dir, _logs) = logged(|| relative_dir(Path::new("/work"), Path::new("elsewhere/shop")));
        assert_eq!(dir, "elsewhere/shop");
    }

    #[test]
    fn a_directory_outside_the_root_is_a_warning_naming_both() {
        let (_dir, logs) = logged(|| relative_dir(Path::new("/work"), Path::new("elsewhere/shop")));
        assert!(
            logs.contains("WARN")
                && logs.contains("domain crate outside the workspace root")
                && logs.contains("root=/work")
                && logs.contains("dir=elsewhere/shop"),
            "{logs}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_path_part_that_is_not_utf8_is_spelled_with_replacement_characters() {
        use std::os::unix::ffi::OsStrExt as _;

        // Under a subscriber, as the test below: a first call with none can leave the warning's
        // call site off for the other test, when both run as threads of one process.
        let (part, _logs) = logged(|| utf8_part(OsStr::from_bytes(b"sh\xffop")));
        assert_eq!(part, "sh\u{fffd}op");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_part_that_is_not_utf8_is_a_warning_naming_how_it_was_spelled() {
        use std::os::unix::ffi::OsStrExt as _;

        let (_part, logs) = logged(|| utf8_part(OsStr::from_bytes(b"sh\xffop")));
        assert!(
            logs.contains("WARN")
                && logs.contains("path part is not UTF-8")
                && logs.contains("part=\"sh\u{fffd}op\""),
            "{logs}"
        );
    }

    #[test]
    fn a_workspace_with_no_root_manifest_is_depended_on_by_path() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (domain, _logs) = read_logged(root.path(), &dir);
        assert_eq!(domain.dependency_key(), "domain");
    }

    #[test]
    fn a_workspace_with_no_root_manifest_is_a_warning_carrying_the_io_error() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (_domain, logs) = read_logged(root.path(), &dir);
        assert!(
            logs.contains("WARN")
                && logs.contains("workspace manifest unreadable")
                && logs.contains("Io {"),
            "{logs}"
        );
    }

    #[test]
    fn a_root_manifest_that_is_not_toml_is_depended_on_by_path() {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join("Cargo.toml"), "[workspace\n").unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (domain, _logs) = read_logged(root.path(), &dir);
        assert_eq!(domain.dependency_key(), "domain");
    }

    #[test]
    fn a_root_manifest_that_is_not_toml_is_a_warning_carrying_the_parse_error() {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join("Cargo.toml"), "[workspace\n").unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (_domain, logs) = read_logged(root.path(), &dir);
        assert!(
            logs.contains("WARN")
                && logs.contains("workspace manifest unreadable")
                && logs.contains("TomlSyntax {"),
            "{logs}"
        );
    }

    #[test]
    fn checking_the_root_manifest_is_a_span_naming_the_root_and_the_package() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (_domain, logs) = read_logged(root.path(), &dir);
        assert_span(
            &logs,
            "workspace_declares",
            &[
                ("root", &root.path().display().to_string()),
                ("package", "\"domain_shared\""),
            ],
        );
    }

    #[test]
    fn finding_the_package_is_a_span_naming_the_manifest() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (_domain, logs) = read_logged(root.path(), &dir);
        assert_span(
            &logs,
            "package_of",
            &[("path", &dir.join("Cargo.toml").display().to_string())],
        );
    }

    #[test]
    fn reading_a_domain_crate_is_a_span_naming_the_root_and_the_directory() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (_domain, logs) = read_logged(root.path(), &dir);
        assert_span(
            &logs,
            "read",
            &[
                ("root", &root.path().display().to_string()),
                ("dir", &dir.display().to_string()),
            ],
        );
    }
}
