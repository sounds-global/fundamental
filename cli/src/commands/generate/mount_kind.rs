//! [`MountKind`]: what a generator made, as the mount lists of an app list it.

use super::MountList;
use crate::Surface;
use crate::helpers::{DomainCargoFeature, Manifest};

/// What a generator made that an app serves by naming it in a mount list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MountKind {
    /// An action, served by an API, web or native app.
    Action,
    /// A slice, served by a sync server and synced by a native host.
    Slice,
    /// A projection, kept fresh by a sync server.
    Projection,
    /// An event, a message a worker subscribes to.
    Event,
    /// A namespace, an authorization object type the schema of any app can assemble.
    Namespace,
}

impl MountKind {
    /// The item's noun, as the prompt and the output name it.
    pub(crate) fn noun(self) -> &'static str {
        match self {
            Self::Action => "action",
            Self::Slice => "slice",
            Self::Projection => "projection",
            Self::Event => "event",
            Self::Namespace => "namespace",
        }
    }

    /// The mount lists the app `app` of `manifest` names the item in, by its surfaces: none
    /// when it has no surface that serves the item.
    ///
    /// An action is listed in the `mount_actions!` an API, web or native app's library holds. A
    /// slice is listed in the `mount_slices!` of a sync app that runs a server, which a native
    /// app without a web surface does not, and in the `mount_device_slices!` of a native sync
    /// app. A projection is listed in the `mount_projections!` of a sync app that runs a server.
    /// An event is listed in the `mount_messages!` of a worker app. A namespace is listed in the
    /// `assemble_schema!` of any app the manifest declares, whatever its surfaces.
    pub(crate) fn lists(self, manifest: &Manifest, app: &str) -> Vec<MountList> {
        let has = |surface| manifest.has_surface(app, surface);
        // A sync app runs a server unless it is native without a web surface.
        let runs_sync_server = has(Surface::Sync) && (has(Surface::Web) || !has(Surface::Native));
        match self {
            Self::Action if has(Surface::Api) || has(Surface::Web) || has(Surface::Native) => {
                vec![MountList::Actions]
            }
            Self::Action => Vec::new(),
            Self::Slice if has(Surface::Sync) => {
                let mut lists = Vec::new();
                if runs_sync_server {
                    lists.push(MountList::Slices);
                }
                if has(Surface::Native) {
                    lists.push(MountList::DeviceSlices);
                }
                lists
            }
            Self::Slice => Vec::new(),
            Self::Projection if runs_sync_server => vec![MountList::Projections],
            Self::Projection => Vec::new(),
            Self::Event if has(Surface::Worker) => vec![MountList::Messages],
            Self::Event => Vec::new(),
            Self::Namespace if manifest.has_app(app) => vec![MountList::Namespaces],
            Self::Namespace => Vec::new(),
        }
    }

    /// The feature of its domain an app that serves the item asks for, since the item's module
    /// is built under it: `events` for an event, `authz` for a namespace, none for the others.
    pub(crate) fn domain_feature(self) -> Option<DomainCargoFeature> {
        match self {
            Self::Event => Some(DomainCargoFeature::Events),
            Self::Namespace => Some(DomainCargoFeature::Authz),
            Self::Action | Self::Slice | Self::Projection => None,
        }
    }

    /// The list a server names the item in, as the line printed for an app with no list shows it.
    pub(crate) fn server_list(self) -> MountList {
        match self {
            Self::Action => MountList::Actions,
            Self::Slice => MountList::Slices,
            Self::Projection => MountList::Projections,
            Self::Event => MountList::Messages,
            Self::Namespace => MountList::Namespaces,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    /// The manifest of a project whose apps each declare the surfaces `(app, surfaces)` names.
    fn manifest_of(apps: &[(&str, &[&str])]) -> (TempDir, Manifest) {
        let tmp = TempDir::new().unwrap();
        let mut body = String::from("[project]\nname = \"acme\"\n");
        for (app, surfaces) in apps {
            body.push_str(&format!("\n[apps.{app}]\n"));
            for (port, surface) in (9100..).zip(surfaces.iter()) {
                body.push_str(&format!("{surface} = {{ port = {port} }}\n"));
            }
        }
        let path = tmp.path().join("fun.toml");
        fs::write(&path, body).unwrap();
        let manifest = Manifest::load(&path).unwrap();
        (tmp, manifest)
    }

    fn lists_of(kind: MountKind, surfaces: &[&str]) -> Vec<MountList> {
        let (_tmp, manifest) = manifest_of(&[("main", surfaces)]);
        kind.lists(&manifest, "main")
    }

    #[test]
    fn an_event_asks_its_domain_for_events() {
        assert_eq!(
            MountKind::Event.domain_feature(),
            Some(DomainCargoFeature::Events)
        );
    }

    #[test]
    fn a_namespace_asks_its_domain_for_authz() {
        assert_eq!(
            MountKind::Namespace.domain_feature(),
            Some(DomainCargoFeature::Authz)
        );
    }

    #[test]
    fn an_action_a_slice_and_a_projection_ask_their_domain_for_no_feature() {
        for kind in [MountKind::Action, MountKind::Slice, MountKind::Projection] {
            assert_eq!(kind.domain_feature(), None, "{kind:?}");
        }
    }

    #[test]
    fn an_action_is_listed_in_an_api_app() {
        assert_eq!(lists_of(MountKind::Action, &["api"]), [MountList::Actions]);
    }

    #[test]
    fn an_action_is_listed_in_a_web_app() {
        assert_eq!(lists_of(MountKind::Action, &["web"]), [MountList::Actions]);
    }

    #[test]
    fn an_action_is_listed_in_a_native_app() {
        assert_eq!(
            lists_of(MountKind::Action, &["native"]),
            [MountList::Actions]
        );
    }

    #[test]
    fn an_action_is_listed_once_in_an_app_with_several_surfaces_that_serve_it() {
        assert_eq!(
            lists_of(MountKind::Action, &["api", "web", "native"]),
            [MountList::Actions]
        );
    }

    #[test]
    fn an_action_is_listed_nowhere_in_a_worker_only_app() {
        assert!(lists_of(MountKind::Action, &["worker"]).is_empty());
    }

    #[test]
    fn an_action_is_listed_nowhere_in_an_app_the_manifest_does_not_declare() {
        let (_tmp, manifest) = manifest_of(&[("main", &["api"])]);
        assert!(MountKind::Action.lists(&manifest, "other").is_empty());
    }

    #[test]
    fn a_slice_is_listed_in_the_server_list_of_a_sync_app_without_native() {
        assert_eq!(lists_of(MountKind::Slice, &["sync"]), [MountList::Slices]);
    }

    #[test]
    fn a_slice_is_listed_in_both_lists_of_a_web_and_native_sync_app() {
        assert_eq!(
            lists_of(MountKind::Slice, &["web", "native", "sync"]),
            [MountList::Slices, MountList::DeviceSlices]
        );
    }

    #[test]
    fn a_slice_is_listed_only_in_the_device_list_of_a_native_only_sync_app() {
        assert_eq!(
            lists_of(MountKind::Slice, &["native", "sync"]),
            [MountList::DeviceSlices]
        );
    }

    #[test]
    fn a_slice_is_listed_nowhere_in_an_app_without_sync() {
        assert!(lists_of(MountKind::Slice, &["web", "native"]).is_empty());
    }

    #[test]
    fn a_slice_is_listed_nowhere_in_a_worker_only_app() {
        assert!(lists_of(MountKind::Slice, &["worker"]).is_empty());
    }

    #[test]
    fn a_projection_is_listed_in_the_projections_list_of_a_sync_app() {
        assert_eq!(
            lists_of(MountKind::Projection, &["sync"]),
            [MountList::Projections]
        );
    }

    #[test]
    fn a_projection_is_listed_in_a_web_and_native_sync_app_that_runs_a_server() {
        assert_eq!(
            lists_of(MountKind::Projection, &["web", "native", "sync"]),
            [MountList::Projections]
        );
    }

    #[test]
    fn a_projection_is_listed_nowhere_in_a_native_only_sync_app_that_runs_no_server() {
        assert!(lists_of(MountKind::Projection, &["native", "sync"]).is_empty());
    }

    #[test]
    fn a_projection_is_listed_nowhere_in_an_app_without_sync() {
        assert!(lists_of(MountKind::Projection, &["api", "web"]).is_empty());
    }

    #[test]
    fn an_event_is_listed_in_the_messages_list_of_a_worker_app() {
        assert_eq!(
            lists_of(MountKind::Event, &["worker"]),
            [MountList::Messages]
        );
    }

    #[test]
    fn an_event_is_listed_in_a_web_app_that_also_runs_a_worker() {
        assert_eq!(
            lists_of(MountKind::Event, &["web", "worker"]),
            [MountList::Messages]
        );
    }

    #[test]
    fn an_event_is_listed_nowhere_in_an_app_without_a_worker() {
        assert!(lists_of(MountKind::Event, &["api", "web", "socket", "sync"]).is_empty());
    }

    #[test]
    fn a_namespace_is_listed_in_the_assembled_schema_of_an_app_of_any_surface() {
        for surfaces in [&["api"][..], &["worker"], &["web", "sync"], &[]] {
            assert_eq!(
                lists_of(MountKind::Namespace, surfaces),
                [MountList::Namespaces],
                "{surfaces:?}"
            );
        }
    }

    #[test]
    fn a_namespace_is_listed_nowhere_in_an_app_the_manifest_does_not_declare() {
        let (_tmp, manifest) = manifest_of(&[("main", &["api"])]);
        assert!(MountKind::Namespace.lists(&manifest, "other").is_empty());
    }

    #[test]
    fn each_kind_is_named_by_its_noun() {
        assert_eq!(MountKind::Action.noun(), "action");
        assert_eq!(MountKind::Slice.noun(), "slice");
        assert_eq!(MountKind::Projection.noun(), "projection");
        assert_eq!(MountKind::Event.noun(), "event");
        assert_eq!(MountKind::Namespace.noun(), "namespace");
    }

    #[test]
    fn each_kind_names_the_list_a_server_serves_it_from() {
        assert_eq!(MountKind::Action.server_list(), MountList::Actions);
        assert_eq!(MountKind::Slice.server_list(), MountList::Slices);
        assert_eq!(MountKind::Projection.server_list(), MountList::Projections);
        assert_eq!(MountKind::Event.server_list(), MountList::Messages);
        assert_eq!(MountKind::Namespace.server_list(), MountList::Namespaces);
    }
}
