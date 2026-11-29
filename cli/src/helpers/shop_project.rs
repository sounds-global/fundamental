//! [`ShopProject`]: a project on disk for a unit test, whose app `www` depends on `domain/shop`.

use std::fs;
use std::path::PathBuf;

use fundamental_manifest::Manifest;
use tempfile::TempDir;

use crate::helpers::Project;

const WORKSPACE: &str = "[workspace]\nmembers = [\"domain/shop\", \"apps/www\"]\n\n\
    [workspace.dependencies]\ndomain_shop = { path = \"domain/shop\" }\n";
const SHOP: &str = "[package]\nname = \"domain_shop\"\n\n[dependencies]\n\
    fundamental = { workspace = true }\n\n[features]\nserver = [\"fundamental/server\"]\n";
const BILLING: &str = "[package]\nname = \"domain_billing\"\n";
const BILLING_DECLARED: &str = "domain_billing = { path = \"domain/billing\" }\n";
const APP: &str = "[package]\nname = \"www\"\n\n[dependencies]\n\
    fundamental = { workspace = true, features = [\"app\"] }\n\
    domain_shop = { workspace = true, features = [\"server\"] }\n";

/// A project in a temporary directory, removed when dropped: the domain crate `domain/shop`
/// (package `domain_shop`, declared by the workspace) and the app `www` that depends on it.
pub(crate) struct ShopProject {
    root: TempDir,
    project: Project,
}

impl ShopProject {
    /// The library of `www` as the project starts with it: an `app()` with no surface.
    pub(crate) const LIB: &str =
        "pub fn app() -> fundamental::App<()> {\n    fundamental::app!()\n}\n";

    /// Writes the project and locates it.
    ///
    /// # Panics
    /// If the temporary directory or a file in it cannot be written.
    pub(crate) fn new() -> Self {
        let root = TempDir::new().expect("a temporary directory");
        let project = Project::discover_from(write_marker(&root).as_path()).expect("the project");
        let shop = Self { root, project };
        shop.put("Cargo.toml", WORKSPACE);
        shop.put("domain/shop/Cargo.toml", SHOP);
        shop.put("apps/www/Cargo.toml", APP);
        shop.put("apps/www/src/lib.rs", Self::LIB);
        shop
    }

    /// The project with a second domain crate, `domain/billing` (package `domain_billing`),
    /// which declares no feature and which the workspace does not declare as a dependency: a
    /// domain added by hand as a directory only.
    ///
    /// # Panics
    /// As [`Self::new`].
    pub(crate) fn beside_an_undeclared_billing() -> Self {
        let shop = Self::new();
        shop.put("domain/billing/Cargo.toml", BILLING);
        shop
    }

    /// The project with a second domain crate, `domain/billing` (package `domain_billing`),
    /// which declares no feature; the workspace declares both domains as dependencies.
    ///
    /// # Panics
    /// As [`Self::new`].
    pub(crate) fn beside_a_bare_billing() -> Self {
        let shop = Self::beside_an_undeclared_billing();
        shop.put("Cargo.toml", &format!("{WORKSPACE}{BILLING_DECLARED}"));
        shop
    }

    /// The located project.
    pub(crate) fn project(&self) -> &Project {
        &self.project
    }

    /// Where `file`, a path relative to the project root, lies on disk.
    pub(crate) fn path(&self, file: &str) -> PathBuf {
        self.root.path().join(file)
    }

    /// Writes `text` to `file`, creating its directory.
    ///
    /// # Panics
    /// If it cannot be written.
    pub(crate) fn put(&self, file: &str, text: &str) {
        let path = self.path(file);
        fs::create_dir_all(path.parent().expect("a file under the root")).expect("its directory");
        fs::write(path, text).expect("the file");
    }

    /// The text of `file`.
    ///
    /// # Panics
    /// If it cannot be read.
    pub(crate) fn read(&self, file: &str) -> String {
        fs::read_to_string(self.path(file)).expect("the file")
    }

    /// Removes `file`.
    ///
    /// # Panics
    /// If it cannot be removed.
    pub(crate) fn remove(&self, file: &str) {
        fs::remove_file(self.path(file)).expect("removed");
    }
}

/// Writes the `fun.toml` that marks `root` as a project, answering the root.
fn write_marker(root: &TempDir) -> PathBuf {
    fs::write(root.path().join(Manifest::FILE), "[project]\n").expect("the marker");
    root.path().to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_is_located_at_its_temporary_root() {
        let shop = ShopProject::new();
        assert_eq!(shop.project().root(), shop.path(""));
    }

    #[test]
    fn a_bare_billing_is_a_second_domain_the_workspace_declares() {
        let shop = ShopProject::beside_a_bare_billing();
        let crates = shop.project().domain_crates();
        assert_eq!(crates.names().collect::<Vec<_>>(), ["billing", "shop"]);
        assert!(shop.read("Cargo.toml").contains(BILLING_DECLARED));
    }

    #[test]
    fn an_undeclared_billing_is_a_second_domain_the_workspace_does_not_declare() {
        let shop = ShopProject::beside_an_undeclared_billing();
        let crates = shop.project().domain_crates();
        assert_eq!(crates.names().collect::<Vec<_>>(), ["billing", "shop"]);
        assert_eq!(shop.read("Cargo.toml"), WORKSPACE);
    }

    #[test]
    fn a_file_put_is_read_back() {
        let shop = ShopProject::new();
        shop.put("apps/www/notes/a.txt", "kept");
        assert_eq!(shop.read("apps/www/notes/a.txt"), "kept");
    }

    #[test]
    fn a_file_removed_is_gone() {
        let shop = ShopProject::new();
        shop.remove("apps/www/Cargo.toml");
        assert!(!shop.path("apps/www/Cargo.toml").exists());
    }
}
