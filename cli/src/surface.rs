//! The [`Surface`] a generated app can expose.

use clap::ValueEnum;

use crate::helpers::DomainCargoFeature;

/// A runtime surface a generated app can expose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, ValueEnum)]
pub(crate) enum Surface {
    /// NATS consumer: subscribes to subjects and processes messages.
    Worker,
    /// WebSocket server: action-routed, typed message handlers.
    Socket,
    /// HTTP API server: typed request/response handlers on a router.
    Api,
    /// Server-rendered web: SSR pages with opt-in `#[island]` interactivity.
    Web,
    /// Slice-sync WebSocket server: serves offline-first `#[slice]` subscriptions.
    Sync,
    /// Native (Tauri) desktop + mobile app: the same pages served in-process.
    Native,
}

impl Surface {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Surface::Worker => "worker",
            Surface::Socket => "socket",
            Surface::Api => "api",
            Surface::Web => "web",
            Surface::Sync => "sync",
            Surface::Native => "native",
        }
    }

    /// The default listen port for this surface when none is given.
    pub(crate) fn default_port(self) -> u16 {
        match self {
            // A native app's pages are served in-process.
            Surface::Worker | Surface::Socket | Surface::Native => 9000,
            Surface::Api => 16001,
            Surface::Web => 11001,
            Surface::Sync => 9100,
        }
    }

    /// The feature of the `fundamental` umbrella crate an app serves this surface under: `nats`
    /// for a worker, `ws` for a socket, `api` for an API, `sync_server` for a sync server; `None`
    /// for a surface that needs none (web and native, which their own crates serve).
    pub(crate) const fn fundamental_feature(self) -> Option<&'static str> {
        match self {
            Surface::Worker => Some("nats"),
            Surface::Socket => Some("ws"),
            Surface::Api => Some("api"),
            Surface::Sync => Some("sync_server"),
            Surface::Web | Surface::Native => None,
        }
    }

    /// Whether an app serving this surface pulls sqlx, and so needs the workspace's
    /// `sqlx-sqlite` patch: every server surface does, through what its app asks of
    /// `fundamental`; the native surface alone does not.
    pub(crate) const fn brings_sqlx(self) -> bool {
        match self {
            Surface::Worker | Surface::Socket | Surface::Api | Surface::Web | Surface::Sync => true,
            Surface::Native => false,
        }
    }

    /// The feature this surface asks of each of its app's domains: `sync-server` for the slices
    /// a sync surface serves, `events` for the messages a worker subscribes to; `None` for a
    /// surface that asks none.
    pub(crate) const fn domain_feature(self) -> Option<DomainCargoFeature> {
        match self {
            Surface::Sync => Some(DomainCargoFeature::SyncServer),
            Surface::Worker => Some(DomainCargoFeature::Events),
            Surface::Api | Surface::Socket | Surface::Web | Surface::Native => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_is_served_under_nats() {
        assert_eq!(Surface::Worker.fundamental_feature(), Some("nats"));
    }

    #[test]
    fn a_socket_is_served_under_ws() {
        assert_eq!(Surface::Socket.fundamental_feature(), Some("ws"));
    }

    #[test]
    fn an_api_is_served_under_api() {
        assert_eq!(Surface::Api.fundamental_feature(), Some("api"));
    }

    #[test]
    fn a_sync_surface_is_served_under_the_sync_server() {
        assert_eq!(Surface::Sync.fundamental_feature(), Some("sync_server"));
    }

    #[test]
    fn the_web_and_native_surfaces_need_no_fundamental_feature() {
        for surface in [Surface::Web, Surface::Native] {
            assert_eq!(surface.fundamental_feature(), None, "{surface:?}");
        }
    }

    #[test]
    fn every_surface_but_native_brings_sqlx() {
        for surface in [
            Surface::Worker,
            Surface::Socket,
            Surface::Api,
            Surface::Web,
            Surface::Sync,
        ] {
            assert!(surface.brings_sqlx(), "{surface:?}");
        }
        assert!(!Surface::Native.brings_sqlx());
    }

    #[test]
    fn a_sync_surface_asks_its_domains_for_the_sync_server() {
        assert_eq!(
            Surface::Sync.domain_feature(),
            Some(DomainCargoFeature::SyncServer)
        );
    }

    #[test]
    fn a_worker_asks_its_domains_for_events() {
        assert_eq!(
            Surface::Worker.domain_feature(),
            Some(DomainCargoFeature::Events)
        );
    }

    #[test]
    fn the_other_surfaces_ask_their_domains_for_nothing() {
        for surface in [Surface::Api, Surface::Socket, Surface::Web, Surface::Native] {
            assert_eq!(surface.domain_feature(), None, "{surface:?}");
        }
    }
}
