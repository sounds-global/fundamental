//! [`DomainCrate`]: a domain crate an app depends on, wherever it lives.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use toml_edit::DocumentMut;
use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::{CrateManifest, DomainName, sanitize_crate_name};

/// The features the domain crate `fun new` writes declares for an app to ask for.
const SCAFFOLDED_FEATURES: [&str; 2] = ["server", "sync-server"];

/// A domain crate a generated app depends on: `domain/<name>/`, or the single crate at `domain/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DomainCrate {
    package: String,
    /// Relative to the workspace root, with `/` separators.
    dir: String,
    features: BTreeSet<String>,
    reference: Reference,
}

/// How a member crate's manifest names the domain crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reference {
    /// Under the domain's own package name, through `[workspace.dependencies]`.
    Workspace,
    /// Under the fixed alias `domain`, by path: the single layout, or a workspace that does not declare it.
    Alias,
}

impl DomainCrate {
    /// The crate `fun new` scaffolds at `domain/<name>/` as the package `domain_<name>`.
    pub(crate) fn scaffolded(name: &DomainName) -> Self {
        let name = name.as_str();
        Self::as_scaffolded(
            format!("domain_{name}"),
            format!("domain/{name}"),
            Reference::Workspace,
        )
    }

    /// The single crate at `domain/`, as a project created before `domain/<name>/` has it.
    pub(crate) fn single() -> Self {
        Self::as_scaffolded("domain".to_owned(), "domain".to_owned(), Reference::Alias)
    }

    /// A crate with the features `fun new` gives a domain crate.
    fn as_scaffolded(package: String, dir: String, reference: Reference) -> Self {
        Self {
            package,
            dir,
            features: SCAFFOLDED_FEATURES.map(str::to_owned).into(),
            reference,
        }
    }

    /// Reads the crate at `dir`, a directory under the workspace `root`.
    ///
    /// It is a workspace dependency when the root manifest declares its package under
    /// `[workspace.dependencies]`, and the path dependency `domain` otherwise.
    ///
    /// # Errors
    /// [`CliError::Io`] or [`CliError::TomlParse`] when its `Cargo.toml` cannot be read or names no package.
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
        let features = manifest.feature_names().into_iter().collect();
        let dir = dir
            .strip_prefix(root)
            .unwrap_or(dir)
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let reference = if workspace_declares(root, &package) {
            Reference::Workspace
        } else {
            Reference::Alias
        };
        debug!(
            package,
            dir,
            ?reference,
            "read a domain crate an app depends on"
        );
        Ok(Self {
            package,
            dir,
            features,
            reference,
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
        match self.reference {
            Reference::Workspace => &self.package,
            Reference::Alias => "domain",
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
        match self.reference {
            Reference::Workspace => {
                format!("{} = {{ workspace = true{features} }}", self.package)
            }
            Reference::Alias => {
                let path = format!("{}{}", "../".repeat(depth), self.dir);
                let package = if self.package == "domain" {
                    String::new()
                } else {
                    format!("package = \"{}\", ", self.package)
                };
                format!("domain = {{ {package}path = \"{path}\"{features} }}")
            }
        }
    }
}

/// Whether the root manifest's `[workspace.dependencies]` declares `package`.
///
/// A root manifest that cannot be read or parsed declares nothing: the caller then writes the
/// path dependency, which needs no workspace table.
#[instrument(skip_all, fields(root = %root.display(), package))]
fn workspace_declares(root: &Path, package: &str) -> bool {
    workspace_manifest(&root.join("Cargo.toml"))
        .as_ref()
        .and_then(|doc| doc.get("workspace"))
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(|dependencies| dependencies.get(package))
        .is_some()
}

/// The root manifest at `path`; one that cannot be read or parsed is logged and answers `None`.
#[instrument(skip_all, fields(path = %path.display()))]
fn workspace_manifest(path: &Path) -> Option<DocumentMut> {
    let text = fs::read_to_string(path)
        .inspect_err(|error| {
            warn!(path = %path.display(), %error, "workspace manifest unreadable; depending on the domain by path");
        })
        .ok()?;
    text.parse::<DocumentMut>()
        .inspect_err(|error| {
            warn!(path = %path.display(), %error, "workspace manifest is not TOML; depending on the domain by path");
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use fundamental_observability::testing::CapturedLogs;
    use tempfile::TempDir;
    use tracing::subscriber::with_default;
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;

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
        let captured = CapturedLogs::default();
        let subscriber = tracing_subscriber::registry().with(captured.layer());
        let domain = with_default(subscriber, || DomainCrate::read(root, dir)).expect("read");
        (domain, captured.text())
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
    fn the_scaffolded_and_the_single_crate_declare_the_same_features() {
        assert!(scaffolded("acme").require(&SCAFFOLDED_FEATURES).is_ok());
        assert!(DomainCrate::single().require(&SCAFFOLDED_FEATURES).is_ok());
    }

    #[test]
    fn the_single_crate_at_domain_keeps_its_alias_and_its_path() {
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
        let domain = DomainCrate::read(root.path(), &dir).unwrap();
        assert_eq!(domain.crate_name(), "domain");
        assert_eq!(domain.dependency_key(), "domain");
        assert_eq!(
            domain.dependency(2, &["server"]),
            "domain = { path = \"../../domain\", features = [\"server\"] }"
        );
        assert_eq!(
            domain.dependency(3, &[]),
            "domain = { path = \"../../../domain\" }"
        );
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
    }

    #[test]
    fn a_root_manifest_that_is_not_toml_is_logged_and_depended_on_by_path() {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join("Cargo.toml"), "[workspace\n").unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (domain, logs) = read_logged(root.path(), &dir);
        assert_eq!(domain.dependency_key(), "domain");
        assert!(
            logs.contains("WARN") && logs.contains("workspace manifest is not TOML"),
            "{logs}"
        );
    }

    #[test]
    fn reading_the_root_manifest_is_a_span_naming_the_package_and_the_path() {
        let root = TempDir::new().unwrap();
        let dir = crate_at(root.path(), "domain/shared", SHARED);
        let (_domain, logs) = read_logged(root.path(), &dir);
        assert!(logs.contains("workspace_declares{"), "{logs}");
        assert!(logs.contains("package=\"domain_shared\""), "{logs}");
        assert!(logs.contains("workspace_manifest{path="), "{logs}");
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
