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
    /// crate root (`domain_acme::CreateInvoice`), a slice, a projection, an event or a namespace
    /// by its module (`domain_acme::slices::Mine`, `domain_acme::projections::Summary`,
    /// `domain_acme::events::OrderPlaced`, `domain_acme::authz::Document`).
    pub(crate) fn new(kind: MountKind, domain: &DomainCrate, pascal: &str) -> Self {
        let path = match kind {
            MountKind::Action => format!("{}::{pascal}", domain.crate_name()),
            MountKind::Slice => module_path(domain, DomainModule::Slices, pascal),
            MountKind::Projection => module_path(domain, DomainModule::Projections, pascal),
            MountKind::Event => module_path(domain, DomainModule::Events, pascal),
            MountKind::Namespace => module_path(domain, DomainModule::Authz, pascal),
        };
        Self { kind, path }
    }

    /// What the generator made.
    pub(crate) fn kind(&self) -> MountKind {
        self.kind
    }

    /// The item by its path in its domain: `domain_acme::CreateInvoice`,
    /// `domain_acme::slices::Mine`.
    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    /// The line that imports the item into an app's library before its mount list names it, for
    /// an item listed by its bare name: an action, `use domain_acme::CreateInvoice;`. `None` for
    /// an item its list names by its path.
    ///
    /// A web app's `mount_actions!` writes the client stubs in a generated `actions` module and
    /// reaches each action from there, where a crate name is not found but an import of the
    /// crate root is; the bare name also puts the stub at `actions::<name>`.
    pub(crate) fn import(&self) -> Option<String> {
        match self.kind {
            MountKind::Action => Some(format!("use {};", self.path)),
            MountKind::Slice | MountKind::Projection | MountKind::Event | MountKind::Namespace => {
                None
            }
        }
    }

    /// What the app's mount list names the item by: its bare name when it is imported
    /// ([`Self::import`]), its path otherwise.
    pub(crate) fn entry(&self) -> &str {
        match self.import() {
            Some(_) => self.path.rsplit("::").next().unwrap_or(&self.path),
            None => &self.path,
        }
    }
}

/// `pascal` by its path in `module` of `domain`: `domain_acme::slices::Mine`.
fn module_path(domain: &DomainCrate, module: DomainModule, pascal: &str) -> String {
    format!("{}::{}::{pascal}", domain.crate_name(), module.name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_projection_is_named_by_its_path_in_the_projections_module() {
        let item = MountedItem::new(
            MountKind::Projection,
            &DomainCrate::scaffolded_as("shop"),
            "Summary",
        );
        assert_eq!(item.path(), "domain_shop::projections::Summary");
    }

    #[test]
    fn an_event_is_named_by_its_path_in_the_events_module() {
        let item = MountedItem::new(
            MountKind::Event,
            &DomainCrate::scaffolded_as("shop"),
            "OrderPlaced",
        );
        assert_eq!(item.path(), "domain_shop::events::OrderPlaced");
    }

    #[test]
    fn a_namespace_is_named_by_its_path_in_the_authz_module() {
        let item = MountedItem::new(
            MountKind::Namespace,
            &DomainCrate::scaffolded_as("shop"),
            "Document",
        );
        assert_eq!(item.path(), "domain_shop::authz::Document");
    }
}
