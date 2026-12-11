//! [`DomainCargoFeature`]: a Cargo feature a domain crate declares for its apps to ask for.

use crate::helpers::quoted_list;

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
    /// `events`: the messaging the `events` module's `#[derive(Message)]` types need, which an
    /// app that publishes or subscribes to them asks for; the browser build never does.
    Events,
    /// `authz`: the authorization schema the `authz` module's `#[derive(Namespace)]` types need,
    /// which an app that assembles their schema asks for.
    Authz,
}

impl DomainCargoFeature {
    /// Every feature, in the order `[features]` lists them.
    pub(crate) const ALL: [Self; 6] = [
        Self::Server,
        Self::Sync,
        Self::Device,
        Self::SyncServer,
        Self::Events,
        Self::Authz,
    ];

    /// The feature named `name` in `[features]`; `None` for any other name.
    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|feature| feature.name() == name)
    }

    /// The feature's name in `[features]`.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Sync => "sync",
            Self::Device => "device",
            Self::SyncServer => "sync-server",
            Self::Events => "events",
            Self::Authz => "authz",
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
            Self::Events => &["fundamental/nats"],
            Self::Authz => &["fundamental/authz-schema"],
        }
    }

    /// Whether a domain declaring it puts sqlx in the workspace's crate graph, and so needs the
    /// `sqlx-sqlite` patch: `sync-server` and `events`, whose `fundamental/sync_server` and
    /// `fundamental/nats` pull it. Cargo resolves every feature a member declares, whether an
    /// app asks for it or not.
    pub(crate) const fn brings_sqlx(self) -> bool {
        match self {
            Self::SyncServer | Self::Events => true,
            Self::Server | Self::Sync | Self::Device | Self::Authz => false,
        }
    }

    /// The other features its entries name, which a domain must declare beside it.
    pub(crate) const fn implies(self) -> &'static [Self] {
        match self {
            Self::Server | Self::Sync | Self::Events | Self::Authz => &[],
            Self::Device | Self::SyncServer => &[Self::Sync],
        }
    }

    /// Whether it belongs to slice sync, which `[features]` lists in a group of its own:
    /// `sync`, `device` and `sync-server`, never `server`, `events` or `authz`.
    pub(crate) const fn is_slice_sync(self) -> bool {
        match self {
            Self::Sync | Self::Device | Self::SyncServer => true,
            Self::Server | Self::Events | Self::Authz => false,
        }
    }

    /// The definition as a `[features]` line: `server = ["fundamental/server"]`.
    pub(crate) fn line(self) -> String {
        format!("{} = [{}]", self.name(), quoted_list(self.entries()))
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
    fn a_feature_is_found_by_its_name() {
        assert_eq!(
            DomainCargoFeature::named("sync-server"),
            Some(DomainCargoFeature::SyncServer)
        );
    }

    #[test]
    fn a_name_that_is_no_domain_feature_finds_none() {
        assert_eq!(DomainCargoFeature::named("sql"), None);
    }

    #[test]
    fn events_forward_the_messaging_of_fundamental() {
        assert_eq!(
            DomainCargoFeature::Events.line(),
            "events = [\"fundamental/nats\"]"
        );
    }

    #[test]
    fn events_imply_no_other_feature() {
        assert_eq!(
            DomainCargoFeature::closure([DomainCargoFeature::Events]),
            [DomainCargoFeature::Events]
        );
    }

    #[test]
    fn authz_forwards_the_authorization_schema_of_fundamental() {
        assert_eq!(
            DomainCargoFeature::Authz.line(),
            "authz = [\"fundamental/authz-schema\"]"
        );
    }

    #[test]
    fn authz_implies_no_other_feature() {
        assert_eq!(
            DomainCargoFeature::closure([DomainCargoFeature::Authz]),
            [DomainCargoFeature::Authz]
        );
    }

    #[test]
    fn the_slice_sync_features_are_sync_device_and_sync_server() {
        use DomainCargoFeature::{Device, Sync, SyncServer};
        let sync: Vec<_> = DomainCargoFeature::ALL
            .into_iter()
            .filter(|feature| feature.is_slice_sync())
            .collect();
        assert_eq!(sync, [Sync, Device, SyncServer]);
    }

    #[test]
    fn only_the_sync_server_and_events_bring_sqlx() {
        let bringing: Vec<_> = DomainCargoFeature::ALL
            .into_iter()
            .filter(|feature| feature.brings_sqlx())
            .collect();
        assert_eq!(
            bringing,
            [DomainCargoFeature::SyncServer, DomainCargoFeature::Events]
        );
    }

    #[test]
    fn the_closure_of_nothing_is_empty() {
        assert!(DomainCargoFeature::closure([]).is_empty());
    }
}
