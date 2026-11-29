//! [`DomainModule`]: the modules a domain crate declares in its root.

use crate::helpers::DomainCargoFeature;

/// A module of a domain crate, and the one place its name, its gate and its stub are spelled, so
/// `fun new` and the generators that write into it cannot drift apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DomainModule {
    /// `models`: `#[derive(Model)]` types, always compiled.
    Models,
    /// `actions`: `#[action]` handlers and their request and response types, always compiled.
    Actions,
    /// `slices`: syncable models and their `#[slice]` resolvers, under the `sync` feature.
    Slices,
    /// `projections`: what the sync server keeps fresh, under the `sync-server` feature.
    Projections,
    /// `events`: the `#[derive(Message)]` payloads a publisher and a subscriber share, under the
    /// `events` feature.
    Events,
    /// `authz`: the `#[derive(Namespace)]` authorization object types an app assembles into its
    /// schema, under the `authz` feature.
    Authz,
}

impl DomainModule {
    /// The module's name, which is also its directory under `src/`.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Models => "models",
            Self::Actions => "actions",
            Self::Slices => "slices",
            Self::Projections => "projections",
            Self::Events => "events",
            Self::Authz => "authz",
        }
    }

    /// The crate feature the module is compiled under, `None` for one that is always compiled.
    pub(crate) const fn gate(self) -> Option<DomainCargoFeature> {
        match self {
            Self::Models | Self::Actions => None,
            Self::Slices => Some(DomainCargoFeature::Sync),
            Self::Projections => Some(DomainCargoFeature::SyncServer),
            Self::Events => Some(DomainCargoFeature::Events),
            Self::Authz => Some(DomainCargoFeature::Authz),
        }
    }

    /// The module's declaration line in the crate root: `pub mod <name>;`.
    pub(crate) fn declaration(self) -> String {
        format!("pub mod {};", self.name())
    }

    /// The declaration as the crate root holds it, behind its gate when it has one; each line
    /// ends in a newline.
    pub(crate) fn root_lines(self) -> String {
        match self.gate() {
            Some(gate) => format!(
                "#[cfg(feature = \"{}\")]\n{}\n",
                gate.name(),
                self.declaration()
            ),
            None => format!("{}\n", self.declaration()),
        }
    }

    /// The `mod.rs` a new module starts as: one line of documentation saying what it holds.
    pub(crate) const fn stub(self) -> &'static str {
        match self {
            Self::Models => "//! Domain models (`#[derive(Model)]`).\n",
            Self::Actions => "//! Domain actions (`#[action]`) and their request/response types.\n",
            Self::Slices => "//! Syncable models and their `#[slice]` resolvers.\n",
            Self::Projections => "//! Server-side projections the sync server keeps fresh.\n",
            Self::Events => {
                "//! Message payloads (`#[derive(Message)]`) the domain's publishers and subscribers share.\n"
            }
            Self::Authz => {
                "//! Authorization namespaces (`#[derive(Namespace)]`): the object types the domain's permissions are checked on.\n"
            }
        }
    }

    /// The path a comment names one of its items by: `slices::<Slice>`, `projections::<Projection>`.
    pub(crate) fn item_path(self) -> String {
        let item = match self {
            Self::Models => "Model",
            Self::Actions => "Action",
            Self::Slices => "Slice",
            Self::Projections => "Projection",
            Self::Events => "Message",
            Self::Authz => "Namespace",
        };
        format!("{}::<{item}>", self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_are_gated_on_sync() {
        assert_eq!(
            DomainModule::Slices.root_lines(),
            "#[cfg(feature = \"sync\")]\npub mod slices;\n"
        );
    }

    #[test]
    fn projections_are_gated_on_sync_server() {
        assert_eq!(
            DomainModule::Projections.root_lines(),
            "#[cfg(feature = \"sync-server\")]\npub mod projections;\n"
        );
    }

    #[test]
    fn each_gate_is_a_feature_a_domain_crate_declares() {
        assert_eq!(DomainModule::Slices.gate(), Some(DomainCargoFeature::Sync));
        assert_eq!(
            DomainModule::Projections.gate(),
            Some(DomainCargoFeature::SyncServer)
        );
    }

    #[test]
    fn events_are_gated_on_the_events_feature() {
        assert_eq!(
            DomainModule::Events.root_lines(),
            "#[cfg(feature = \"events\")]\npub mod events;\n"
        );
    }

    #[test]
    fn authz_is_gated_on_the_authz_feature() {
        assert_eq!(
            DomainModule::Authz.root_lines(),
            "#[cfg(feature = \"authz\")]\npub mod authz;\n"
        );
    }

    #[test]
    fn models_are_always_compiled() {
        assert_eq!(DomainModule::Models.root_lines(), "pub mod models;\n");
    }

    #[test]
    fn actions_are_always_compiled() {
        assert_eq!(DomainModule::Actions.root_lines(), "pub mod actions;\n");
    }

    #[test]
    fn item_paths_name_the_module_and_its_marker() {
        assert_eq!(DomainModule::Slices.item_path(), "slices::<Slice>");
        assert_eq!(
            DomainModule::Projections.item_path(),
            "projections::<Projection>"
        );
    }
}
