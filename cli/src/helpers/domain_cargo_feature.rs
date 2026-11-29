//! [`DomainCargoFeature`]: a Cargo feature a domain crate declares for its apps to ask for.

/// A Cargo feature of a domain crate, and the one place its name and definition are spelled, so
/// `fun new` and every command that adds one to an existing domain write it alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum DomainCargoFeature {
    /// `server`: "this build is a server", which an app asks for; the engines join it.
    Server,
    /// `sync`: the slice-sync types both sides share.
    Sync,
    /// `device`: a browser or device build of slice sync.
    Device,
    /// `sync-server`: a slice server's build.
    SyncServer,
}

impl DomainCargoFeature {
    /// The feature's name in `[features]`.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Sync => "sync",
            Self::Device => "device",
            Self::SyncServer => "sync-server",
        }
    }

    /// The entries its definition lists. A domain that defines the feature must list each of
    /// them, and may list more, as `server` lists the engines.
    pub(crate) const fn entries(self) -> &'static [&'static str] {
        match self {
            Self::Server => &["fundamental/server"],
            Self::Sync => &["fundamental/sync"],
            Self::Device => &["sync", "fundamental/ws_client"],
            Self::SyncServer => &["sync", "fundamental/sync_server"],
        }
    }

    /// The other features its entries name, which a domain must declare beside it.
    pub(crate) const fn implies(self) -> &'static [Self] {
        match self {
            Self::Server | Self::Sync => &[],
            Self::Device | Self::SyncServer => &[Self::Sync],
        }
    }

    /// The definition as a `[features]` line: `server = ["fundamental/server"]`.
    pub(crate) fn line(self) -> String {
        let entries: Vec<String> = self
            .entries()
            .iter()
            .map(|entry| format!("\"{entry}\""))
            .collect();
        format!("{} = [{}]", self.name(), entries.join(", "))
    }

    /// Whether the definition `listed` holds every entry the feature needs.
    pub(crate) fn is_defined_by(self, listed: &[String]) -> bool {
        self.entries()
            .iter()
            .all(|entry| listed.iter().any(|held| held == entry))
    }

    /// `features` with every feature they imply, each once, in the order `[features]` lists them.
    pub(crate) fn closure(features: impl IntoIterator<Item = Self>) -> Vec<Self> {
        let mut all: Vec<Self> = features
            .into_iter()
            .flat_map(|feature| feature.implies().iter().copied().chain([feature]))
            .collect();
        all.sort();
        all.dedup();
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feature_is_written_as_its_line() {
        assert_eq!(
            DomainCargoFeature::SyncServer.line(),
            "sync-server = [\"sync\", \"fundamental/sync_server\"]"
        );
    }

    #[test]
    fn a_definition_with_more_entries_still_defines_the_feature() {
        let listed = ["fundamental/server".to_owned(), "sql".to_owned()];
        assert!(DomainCargoFeature::Server.is_defined_by(&listed));
    }

    #[test]
    fn a_definition_missing_an_entry_does_not_define_the_feature() {
        assert!(!DomainCargoFeature::Device.is_defined_by(&["sync".to_owned()]));
    }

    #[test]
    fn an_empty_definition_does_not_define_the_feature() {
        assert!(!DomainCargoFeature::Server.is_defined_by(&[]));
    }

    #[test]
    fn the_closure_brings_the_features_an_entry_names() {
        assert_eq!(
            DomainCargoFeature::closure([DomainCargoFeature::SyncServer]),
            [DomainCargoFeature::Sync, DomainCargoFeature::SyncServer]
        );
    }

    #[test]
    fn the_closure_holds_each_feature_once_in_manifest_order() {
        use DomainCargoFeature::{Device, Server, Sync, SyncServer};
        assert_eq!(
            DomainCargoFeature::closure([SyncServer, Device, Server, Sync]),
            [Server, Sync, Device, SyncServer]
        );
    }

    #[test]
    fn the_closure_of_nothing_is_empty() {
        assert!(DomainCargoFeature::closure([]).is_empty());
    }
}
