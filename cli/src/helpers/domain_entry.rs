//! [`DomainEntry`]: one domain crate of a project, by name and directory.

use std::path::{Path, PathBuf};

/// A domain crate as a command names it (`--domain <name>`) and where it lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DomainEntry {
    name: String,
    dir: PathBuf,
}

impl DomainEntry {
    /// The domain crate `--domain <name>` names, which lies at `dir`.
    pub(crate) fn new(name: impl Into<String>, dir: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            dir: dir.into(),
        }
    }

    /// The name `--domain` takes: the crate's directory name, or `domain` for the single-crate shape.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// The crate's directory, the one holding its `Cargo.toml`.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_yields_its_name_and_directory() {
        let entry = DomainEntry::new("billing", "/p/domain/billing");
        assert_eq!(entry.name(), "billing");
        assert_eq!(entry.dir(), Path::new("/p/domain/billing"));
    }
}
