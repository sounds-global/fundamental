//! [`MountedItem`]: a generated item, as an app's mount lists name it.

use super::{MountKind, MountList, bare_name, pascalize};
use crate::helpers::{AppDomains, DomainCrate, DomainModule};

/// What the package name of a scaffolded domain crate puts before the domain's own name.
const DOMAIN_PREFIX: &str = "domain_";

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

    /// What the app's mount list names the item by: an action by its bare name, imported by
    /// [`Self::import`]; any other item by its path.
    pub(crate) fn entry(&self) -> &str {
        match self.kind {
            MountKind::Action => self.name(),
            MountKind::Slice | MountKind::Projection | MountKind::Event | MountKind::Namespace => {
                &self.path
            }
        }
    }

    /// The item's bare name, the last segment of its path: `CreateInvoice`.
    pub(crate) fn name(&self) -> &str {
        bare_name(&self.path)
    }

    /// The lines that serve the item from `list`, as a developer pastes them into the file that
    /// holds it, in the form the generator writes: for an action its [`Self::import`] then the
    /// list naming it bare, `use domain_acme::CreateInvoice;` and
    /// `fundamental::mount_actions! { CreateInvoice }`; for any other item the list naming it by
    /// its path. Printed beside a list `fun` could not edit, for an app that serves the item.
    pub(crate) fn paste(&self, list: MountList) -> impl Iterator<Item = String> {
        Self::paste_all(std::slice::from_ref(self), list).into_iter()
    }

    /// The lines that serve every one of `items` from `list`, as a developer pastes them: the
    /// [`Self::import`] of each item, in order, then the one list naming each by its
    /// [`Self::entry`]. [`Self::paste`] is this for one item.
    pub(crate) fn paste_all(items: &[Self], list: MountList) -> Vec<String> {
        let entries: Vec<&str> = items.iter().map(Self::entry).collect();
        items
            .iter()
            .filter_map(Self::import)
            .chain([list.line(&entries.join(", "))])
            .collect()
    }

    /// The lines a setup text shows to serve an action of each of `domains` from an app's
    /// `mount_actions!`, in the form `fun generate action` writes: for one domain
    /// `use domain_acme::CreateThing;` and `fundamental::mount_actions! { CreateThing }`; for
    /// several, one sample action per domain in their order, each named after its domain so the
    /// imports do not clash (`CreateSharedThing`, `CreateBillingThing`).
    pub(crate) fn sample_mount(domains: &AppDomains) -> Vec<String> {
        let several = domains.iter().nth(1).is_some();
        let samples: Vec<Self> = domains
            .iter()
            .map(|domain| {
                let pascal = if several {
                    format!("Create{}Thing", domain_pascal(domain))
                } else {
                    "CreateThing".to_owned()
                };
                Self::new(MountKind::Action, domain, &pascal)
            })
            .collect();
        Self::paste_all(&samples, MountList::Actions)
    }

    /// The lines printed for the developer to paste when no app was chosen to serve the item,
    /// naming it in its server list: for an action its [`Self::paste`], `use domain_acme::CreateInvoice;`
    /// then `fundamental::mount_actions! { CreateInvoice }`, which compile in a web app as in an
    /// API app; for any other item the bare macro naming it by its path,
    /// `mount_slices! { domain_acme::slices::Mine }`.
    pub(crate) fn unwired(&self) -> impl Iterator<Item = String> {
        let list = self.kind.server_list();
        let (pasted, bare) = match self.kind {
            MountKind::Action => (Some(self.paste(list)), None),
            MountKind::Slice | MountKind::Projection | MountKind::Event | MountKind::Namespace => (
                None,
                Some(format!("{}! {{ {} }}", list.macro_name(), self.path)),
            ),
        };
        pasted.into_iter().flatten().chain(bare)
    }
}

/// The domain's own name in Pascal case, as an item named after it takes it: `Shared` for
/// `domain_shared`, `Domain` for the single crate `domain`.
fn domain_pascal(domain: &DomainCrate) -> String {
    let name = domain.crate_name();
    pascalize(name.strip_prefix(DOMAIN_PREFIX).unwrap_or(&name))
}

/// `pascal` by its path in `module` of `domain`: `domain_acme::slices::Mine`.
fn module_path(domain: &DomainCrate, module: DomainModule, pascal: &str) -> String {
    format!("{}::{}::{pascal}", domain.crate_name(), module.name())
}

#[cfg(test)]
mod tests {
    use syn::parse_file;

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

    #[test]
    fn an_action_is_imported_and_listed_by_its_bare_name() {
        let item = MountedItem::new(
            MountKind::Action,
            &DomainCrate::scaffolded_as("shop"),
            "Mine",
        );
        assert_eq!(item.import().as_deref(), Some("use domain_shop::Mine;"));
        assert_eq!(item.entry(), "Mine");
    }

    #[test]
    fn a_slice_has_no_import_and_is_listed_by_its_path() {
        let item = MountedItem::new(
            MountKind::Slice,
            &DomainCrate::scaffolded_as("shop"),
            "Mine",
        );
        assert_eq!(item.import(), None);
        assert_eq!(item.entry(), "domain_shop::slices::Mine");
    }

    #[test]
    fn an_action_is_pasted_as_its_import_then_the_list_naming_it_bare() {
        let item = MountedItem::new(
            MountKind::Action,
            &DomainCrate::scaffolded_as("shop"),
            "Mine",
        );
        assert_eq!(
            item.paste(MountList::Actions).collect::<Vec<_>>(),
            [
                "use domain_shop::Mine;",
                "fundamental::mount_actions! { Mine }"
            ]
        );
    }

    #[test]
    fn a_slice_is_pasted_as_the_list_naming_it_by_its_path() {
        let item = MountedItem::new(
            MountKind::Slice,
            &DomainCrate::scaffolded_as("shop"),
            "Mine",
        );
        assert_eq!(
            item.paste(MountList::Slices).collect::<Vec<_>>(),
            ["fundamental::mount_slices! { domain_shop::slices::Mine }"]
        );
    }

    #[test]
    fn the_lines_pasted_for_an_action_parse_as_rust() {
        let item = MountedItem::new(
            MountKind::Action,
            &DomainCrate::scaffolded_as("shop"),
            "Mine",
        );
        let source = item
            .paste(MountList::Actions)
            .collect::<Vec<_>>()
            .join("\n");
        parse_file(&source).unwrap_or_else(|error| panic!("{error}: {source}"));
    }

    #[test]
    fn an_action_left_unwired_is_its_import_then_its_server_list_naming_it_bare() {
        let item = MountedItem::new(
            MountKind::Action,
            &DomainCrate::scaffolded_as("shop"),
            "Mine",
        );
        assert_eq!(
            item.unwired().collect::<Vec<_>>(),
            [
                "use domain_shop::Mine;",
                "fundamental::mount_actions! { Mine }"
            ]
        );
    }

    #[test]
    fn a_slice_left_unwired_is_the_bare_macro_naming_it_by_its_path() {
        let item = MountedItem::new(
            MountKind::Slice,
            &DomainCrate::scaffolded_as("shop"),
            "Mine",
        );
        assert_eq!(
            item.unwired().collect::<Vec<_>>(),
            ["mount_slices! { domain_shop::slices::Mine }"]
        );
    }

    #[test]
    fn the_sample_mount_of_one_domain_imports_its_action_and_lists_it_bare() {
        assert_eq!(
            MountedItem::sample_mount(&AppDomains::scaffolded_as(&["acme"])),
            [
                "use domain_acme::CreateThing;",
                "fundamental::mount_actions! { CreateThing }"
            ]
        );
    }

    #[test]
    fn the_sample_mount_of_the_single_domain_imports_from_domain() {
        assert_eq!(
            MountedItem::sample_mount(&AppDomains::single()),
            [
                "use domain::CreateThing;",
                "fundamental::mount_actions! { CreateThing }"
            ]
        );
    }

    #[test]
    fn the_sample_mount_of_several_domains_names_each_action_after_its_domain_in_order() {
        assert_eq!(
            MountedItem::sample_mount(&AppDomains::scaffolded_as(&["shared", "billing"])),
            [
                "use domain_shared::CreateSharedThing;",
                "use domain_billing::CreateBillingThing;",
                "fundamental::mount_actions! { CreateSharedThing, CreateBillingThing }"
            ]
        );
    }

    #[test]
    fn the_sample_mount_of_several_domains_parses_as_rust() {
        let source = MountedItem::sample_mount(&AppDomains::scaffolded_as(&["shared", "billing"]))
            .join("\n");
        parse_file(&source).unwrap_or_else(|error| panic!("{error}: {source}"));
    }

    #[test]
    fn the_lines_printed_for_an_unwired_action_parse_as_rust() {
        let item = MountedItem::new(
            MountKind::Action,
            &DomainCrate::scaffolded_as("shop"),
            "Mine",
        );
        let source = item.unwired().collect::<Vec<_>>().join("\n");
        parse_file(&source).unwrap_or_else(|error| panic!("{error}: {source}"));
    }
}
