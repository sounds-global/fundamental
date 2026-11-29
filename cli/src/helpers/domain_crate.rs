//! [`DomainCrate`]: a domain crate an app depends on, wherever it lives.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::{CrateManifest, DomainName, sanitize_crate_name};

/// The features the domain crate `fun new` writes declares for an app to ask for.
const SCAFFOLDED_FEATURES: [&str; 2] = ["server", "sync-server"];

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
    features: BTreeSet<String>,
    form: DependencyForm,
}

impl DomainCrate {
    /// The crate `fun new` scaffolds at `domain/<name>/` as the package `domain_<name>`.
    pub(crate) fn scaffolded(name: &DomainName) -> Self {
        let name = name.as_str();
        Self {
            package: format!("{PACKAGE_PREFIX}{name}"),
            dir: format!("{DIR}/{name}"),
            features: SCAFFOLDED_FEATURES.map(str::to_owned).into(),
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
    ///
    /// It stands in for a crate that was never read, so it claims no feature: [`Self::require`]
    /// refuses every one.
    pub(crate) fn single() -> Self {
        Self {
            package: SINGLE_PACKAGE.to_owned(),
            dir: DIR.to_owned(),
            features: BTreeSet::new(),
            form: DependencyForm::Alias,
        }
    }

    /// The crate at `domain/<name>/` whose manifest could not be read, named as `fun new` would name it.
    ///
    /// It stands in for a crate that was never read, so it claims no feature: [`Self::require`]
    /// refuses every one.
    pub(crate) fn unread(name: &str) -> Self {
        Self {
            package: format!("{PACKAGE_PREFIX}{name}"),
            dir: format!("{DIR}/{name}"),
            features: BTreeSet::new(),
            form: DependencyForm::Workspace,
        }
    }

    /// Reads the crate at `dir`, a directory under the workspace `root`.
    ///
    /// It is a workspace dependency when the root manifest declares its package under
    /// `[workspace.dependencies]`, and the path dependency `domain` otherwise.
    ///
    /// # Errors
    /// [`CliError::Io`] or [`CliError::TomlParse`] when its `Cargo.toml` cannot be read or names no package.
    #[instrument(fields(root = %root.display(), dir = %dir.display()))]
    pub(crate) fn read(root: &Path, dir: &Path) -> Result<Self, CliError> {
        let path = dir.join("Cargo.toml");
        let manifest = CrateManifest::load(&path)?;
        let package = package_of(&manifest, &path)?;
        let form = DependencyForm::of(root, &package);
        Ok(Self {
            package,
            dir: relative_dir(root, dir),
            features: manifest.feature_names().into_iter().collect(),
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

    /// Refuses a feature the crate does not declare, which cargo would refuse later and less clearly.
    ///
    /// # Errors
    /// [`CliError::DomainFeatureMissing`] naming the crate and the feature.
    pub(crate) fn require(&self, features: &[&str]) -> Result<(), CliError> {
        match features
            .iter()
            .find(|feature| !self.features.contains(**feature))
        {
            None => Ok(()),
            Some(missing) => Err(CliError::DomainFeatureMissing {
                package: self.package.clone(),
                feature: (*missing).to_owned(),
            }),
        }
    }

    /// Its line in the root manifest's `[workspace.dependencies]`.
    pub(crate) fn workspace_dependency(&self) -> String {
        format!("{} = {{ path = \"{}\" }}", self.package, self.dir)
    }

    /// Its `[dependencies]` line in a crate `depth` directories below the workspace root.
    pub(crate) fn dependency(&self, depth: usize, features: &[&str]) -> String {
        let features = if features.is_empty() {
            String::new()
        } else {
            let listed: Vec<String> = features
                .iter()
                .map(|feature| format!("\"{feature}\""))
                .collect();
            format!(", features = [{}]", listed.join(", "))
        };
        match self.form {
            DependencyForm::Workspace => {
                format!("{} = {{ workspace = true{features} }}", self.package)
            }
            DependencyForm::Alias => {
                let path = format!("{}{}", "../".repeat(depth), self.dir);
                let package = if self.package == ALIAS {
                    String::new()
                } else {
                    format!("package = \"{}\", ", self.package)
                };
                format!("{ALIAS} = {{ {package}path = \"{path}\"{features} }}")
            }
        }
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
    let path = root.join("Cargo.toml");
    CrateManifest::load(&path)
        .inspect_err(|error| {
            warn!(path = %path.display(), ?error, "workspace manifest unreadable; depending on the domain by path");
        })
        .is_ok_and(|manifest| manifest.declares_workspace_dependency(package))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::helpers::logged;

    const SHARED: &str = "[package]\nname = \"domain_shared\"\n[features]\nserver = []\n";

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
    fn the_scaffolded_crate_declares_the_features_fun_new_writes() {
        assert!(scaffolded("acme").require(&SCAFFOLDED_FEATURES).is_ok());
    }

    #[test]
    fn an_unread_crate_is_called_by_the_package_its_directory_implies() {
        assert_eq!(DomainCrate::unread("shop").dependency_key(), "domain_shop");
    }

    #[test]
    fn an_unread_crate_lives_at_its_directory_under_domain() {
        assert_eq!(DomainCrate::unread("shop").dir(), "domain/shop");
    }

    #[test]
    fn an_unread_crate_claims_no_feature() {
        let error = DomainCrate::unread("shop")
            .require(&["server"])
            .expect_err("never read");
        assert!(
            matches!(error, CliError::DomainFeatureMissing { .. }),
            "{error:?}"
        );
    }

    #[test]
    fn the_single_crate_that_was_never_read_claims_no_feature() {
        use fundamental::core::Error as _;

        let refused = DomainCrate::single()
            .require(&["server"])
            .expect_err("no evidence of the feature");
        assert!(
            matches!(
                &refused,
                CliError::DomainFeatureMissing { package, feature }
                    if package == "domain" && feature == "server"
            ),
            "{refused:?}"
        );
        assert_eq!(refused.error_code(), "CLI_054");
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

    #[test]
    fn the_single_crate_read_declares_the_features_its_manifest_lists() {
        assert!(single_read().require(&["server"]).is_ok());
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
    fn a_split_domain_the_workspace_does_not_declare_keeps_the_features_it_lists() {
        assert!(undeclared_read().require(&["server"]).is_ok());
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

        assert_eq!(utf8_part(OsStr::from_bytes(b"sh\xffop")), "sh\u{fffd}op");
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
                && logs.contains("TomlParse {"),
            "{logs}"
        );
    }

    #[test]
    fn checking_the_root_manifest_is_a_span_naming_the_root_and_the_package() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (_domain, logs) = read_logged(root.path(), &dir);
        let span = format!(
            "workspace_declares{{root={} package=\"domain_shared\"",
            root.path().display()
        );
        assert!(logs.contains(&span), "{logs}");
    }

    #[test]
    fn finding_the_package_is_a_span_naming_the_manifest() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (_domain, logs) = read_logged(root.path(), &dir);
        let span = format!("package_of{{path={}", dir.join("Cargo.toml").display());
        assert!(logs.contains(&span), "{logs}");
    }

    #[test]
    fn reading_a_domain_crate_is_a_span_naming_the_root_and_the_directory() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (_domain, logs) = read_logged(root.path(), &dir);
        let span = format!("read{{root={} dir={}", root.path().display(), dir.display());
        assert!(logs.contains(&span), "{logs}");
    }

    #[test]
    fn a_feature_the_crate_does_not_declare_is_refused_up_front() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(
            root.path(),
            "domain/shared",
            "[package]\nname = \"domain_shared\"\n",
        );
        let refused = DomainCrate::read(root.path(), &dir)
            .unwrap()
            .require(&["server", "sync-server"])
            .unwrap_err();
        assert!(matches!(
            &refused,
            CliError::DomainFeatureMissing { package, feature }
                if package == "domain_shared" && feature == "server"
        ));
    }
}
