//! [`DomainsProject`]: a project on disk for a unit test, with one bare crate per domain name.

use std::fs;
use std::path::PathBuf;

use fundamental_manifest::Manifest;
use tempfile::TempDir;

use crate::helpers::Project;

/// A project in a temporary directory, removed when dropped: `fun.toml` and, for each name it is
/// made with, `domain/<name>/Cargo.toml` holding an empty `[package]`, enough to be listed as a
/// domain and too little to be read as one.
pub(crate) struct DomainsProject {
    root: TempDir,
    project: Project,
}

impl DomainsProject {
    /// Writes the project with one crate under `domain/` for each of `names`, and locates it.
    ///
    /// # Panics
    /// If the temporary directory or a file in it cannot be written.
    pub(crate) fn new(names: &[&str]) -> Self {
        let root = TempDir::new().expect("a temporary directory");
        fs::write(root.path().join(Manifest::FILE), "[project]\n").expect("the marker");
        for name in names {
            let dir = root.path().join("domain").join(name);
            fs::create_dir_all(&dir).expect("the domain's directory");
            fs::write(dir.join("Cargo.toml"), "[package]\n").expect("the domain's manifest");
        }
        let project = Project::discover_from(root.path()).expect("the project");
        Self { root, project }
    }

    /// The located project.
    pub(crate) fn project(&self) -> &Project {
        &self.project
    }

    /// Where `file`, a path relative to the project root, lies on disk.
    pub(crate) fn path(&self, file: &str) -> PathBuf {
        self.root.path().join(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_is_located_at_its_temporary_root() {
        let fixture = DomainsProject::new(&[]);
        assert_eq!(fixture.project().root(), fixture.path(""));
    }

    #[test]
    fn each_name_gets_a_crate_under_the_domain_directory() {
        let fixture = DomainsProject::new(&["billing", "shared"]);
        assert!(fixture.path("domain/billing/Cargo.toml").is_file());
        assert!(fixture.path("domain/shared/Cargo.toml").is_file());
    }

    #[test]
    fn a_project_made_with_no_name_has_no_domain_directory() {
        let fixture = DomainsProject::new(&[]);
        assert!(!fixture.path("domain").exists());
    }
}
