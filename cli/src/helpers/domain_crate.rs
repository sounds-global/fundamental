//! [`DomainCrate`]: a domain crate an app depends on, wherever it lives.

use std::collections::BTreeSet;
use std::path::Path;

use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::{CrateManifest, DomainName, sanitize_crate_name};

/// The features the domain crate `fun new` writes declares for an app to ask for.
const SCAFFOLDED_FEATURES: [&str; 2] = ["server", "sync-server"];

/// The name a member gives a domain crate it depends on by path, and the single crate's package.
const ALIAS: &str = "domain";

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
            package: format!("{ALIAS}_{name}"),
            dir: format!("domain/{name}"),
            features: SCAFFOLDED_FEATURES.map(str::to_owned).into(),
            form: DependencyForm::Workspace,
        }
    }

    /// The single crate at `domain/`, as a project created before `domain/<name>/` has it.
    ///
    /// It stands in for a crate that was never read, so it claims no feature: [`Self::require`]
    /// refuses every one.
    pub(crate) fn single() -> Self {
        Self {
            package: ALIAS.to_owned(),
            dir: "domain".to_owned(),
            features: BTreeSet::new(),
            form: DependencyForm::Alias,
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
    #[expect(clippy::cognitive_complexity, reason = "readability baseline")]
    pub(crate) fn read(root: &Path, dir: &Path) -> Result<Self, CliError> {
        let path = dir.join("Cargo.toml");
        let manifest = CrateManifest::load(&path)?;
        let package = manifest
            .package_name()
            .ok_or_else(|| CliError::TomlParse {
                path: path.display().to_string(),
                reason: "no [package] name".to_owned(),
            })?
            .to_owned();
        let form = DependencyForm::of(root, &package);
        debug!(package, ?form, "read a domain crate an app depends on");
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
        if workspace_declares(root, package) {
            Self::Workspace
        } else {
            Self::Alias
        }
    }
}

/// `dir` relative to the workspace `root`, with `/` separators; `dir` itself when it is not under it.
fn relative_dir(root: &Path, dir: &Path) -> String {
    dir.strip_prefix(root)
        .unwrap_or(dir)
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether the root manifest's `[workspace.dependencies]` declares `package`.
///
/// A root manifest that cannot be read or parsed declares nothing: the caller then writes the
/// path dependency, which needs no workspace table.
#[instrument(skip_all, fields(root = %root.display(), package))]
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

    fn crate_at(root: &Path, dir: &str, manifest: &str) -> std::path::PathBuf {
        let path = root.join(dir);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("Cargo.toml"), manifest).unwrap();
        path
    }

    fn scaffolded(name: &str) -> DomainCrate {
        DomainCrate::scaffolded(&DomainName::parse(name).expect("a valid domain name"))
    }

    /// The crate read at `dir`, with everything logged while reading it.
    fn read_logged(root: &Path, dir: &Path) -> (DomainCrate, String) {
        let (domain, logs) = logged(|| DomainCrate::read(root, dir));
        (domain.expect("read"), logs)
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

    #[test]
    fn a_domain_the_workspace_declares_is_depended_on_by_its_own_name() {
        let root = TempDir::new().unwrap();
        fs::write(
            root.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"domain/shared\"]\n\n[workspace.dependencies]\n\
             domain_shared = { path = \"domain/shared\" }\n",
        )
        .unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let domain = DomainCrate::read(root.path(), &dir).unwrap();
        assert_eq!(domain.crate_name(), "domain_shared");
        assert_eq!(
            domain.dependency(2, &["server"]),
            "domain_shared = { workspace = true, features = [\"server\"] }"
        );
    }

    #[test]
    fn a_split_domain_the_workspace_does_not_declare_is_depended_on_by_path() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let domain = DomainCrate::read(root.path(), &dir).unwrap();
        assert_eq!(domain.crate_name(), "domain");
        assert_eq!(
            domain.dependency(2, &["server"]),
            "domain = { package = \"domain_shared\", path = \"../../domain/shared\", features = [\"server\"] }"
        );
        assert!(domain.require(&["server"]).is_ok());
    }

    #[test]
    fn a_workspace_with_no_root_manifest_is_logged_and_depended_on_by_path() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (domain, logs) = read_logged(root.path(), &dir);
        assert_eq!(domain.dependency_key(), "domain");
        assert!(
            logs.contains("WARN") && logs.contains("workspace manifest unreadable"),
            "{logs}"
        );
        assert!(logs.contains("Io {"), "{logs}");
    }

    #[test]
    fn a_root_manifest_that_is_not_toml_is_logged_and_depended_on_by_path() {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join("Cargo.toml"), "[workspace\n").unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (domain, logs) = read_logged(root.path(), &dir);
        assert_eq!(domain.dependency_key(), "domain");
        assert!(
            logs.contains("WARN") && logs.contains("workspace manifest unreadable"),
            "{logs}"
        );
        assert!(logs.contains("TomlParse {"), "{logs}");
    }

    #[test]
    fn reading_the_root_manifest_is_a_span_naming_the_package_and_the_path() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (_domain, logs) = read_logged(root.path(), &dir);
        assert!(logs.contains("workspace_declares{"), "{logs}");
        assert!(logs.contains("package=\"domain_shared\""), "{logs}");
        assert!(logs.contains("read{root="), "{logs}");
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
