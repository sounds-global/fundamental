//! [`MountedItem`]: a generated item, as an app's mount lists name it.

use super::MountKind;
use crate::helpers::{DomainCrate, DomainModule};

/// What a generator made, and the path a mount list names it by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MountedItem {
    kind: MountKind,
    path: String,
}

impl MountedItem {
    /// The item `pascal` of `kind` generated into `domain`: an action by its re-export at the
    /// crate root (`domain_acme::CreateInvoice`), a slice by its module
    /// (`domain_acme::slices::Mine`).
    pub(crate) fn new(kind: MountKind, domain: &DomainCrate, pascal: &str) -> Self {
        let path = match kind {
            MountKind::Action => format!("{}::{pascal}", domain.crate_name()),
            MountKind::Slice => format!(
                "{}::{}::{pascal}",
                domain.crate_name(),
                DomainModule::Slices.name()
            ),
        };
        Self { kind, path }
    }

    /// What the generator made.
    pub(crate) fn kind(&self) -> MountKind {
        self.kind
    }

    /// The path a mount list names it by.
    pub(crate) fn path(&self) -> &str {
        &self.path
    }
}
