//! [`DomainModule`]: the feature-gated modules every domain crate declares in its root.

/// A feature-gated module of a domain crate, and the one place its name and gate are spelled, so
/// `fun new` and the generators that write into it cannot drift apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DomainModule {
    /// `slices`: syncable models and their `#[slice]` resolvers, under the `sync` feature.
    Slices,
    /// `projections`: what the sync server keeps fresh, under the `sync-server` feature.
    Projections,
}

impl DomainModule {
    /// The module's name, which is also its directory under `src/`.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Slices => "slices",
            Self::Projections => "projections",
        }
    }

    /// The crate feature the module is compiled under.
    pub(crate) const fn gate(self) -> &'static str {
        match self {
            Self::Slices => "sync",
            Self::Projections => "sync-server",
        }
    }

    /// The module's declaration line in the crate root: `pub mod <name>;`.
    pub(crate) fn declaration(self) -> String {
        format!("pub mod {};", self.name())
    }

    /// The declaration behind its gate, two lines that each end in a newline.
    pub(crate) fn gated_declaration(self) -> String {
        format!(
            "#[cfg(feature = \"{}\")]\n{}\n",
            self.gate(),
            self.declaration()
        )
    }

    /// The path a comment names one of its items by: `slices::<Slice>`, `projections::<Projection>`.
    pub(crate) fn item_path(self) -> String {
        let item = match self {
            Self::Slices => "Slice",
            Self::Projections => "Projection",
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
            DomainModule::Slices.gated_declaration(),
            "#[cfg(feature = \"sync\")]\npub mod slices;\n"
        );
    }

    #[test]
    fn projections_are_gated_on_sync_server() {
        assert_eq!(
            DomainModule::Projections.gated_declaration(),
            "#[cfg(feature = \"sync-server\")]\npub mod projections;\n"
        );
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
