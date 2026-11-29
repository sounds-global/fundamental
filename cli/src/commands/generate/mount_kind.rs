//! [`MountKind`]: what a generator made, as the mount lists of an app list it.

use super::MountList;
use crate::Surface;
use crate::helpers::Manifest;

/// What a generator made that an app serves by naming it in a mount list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MountKind {
    /// An action, served by an API, web or native app.
    Action,
    /// A slice, served by a sync server and synced by a native host.
    Slice,
}

impl MountKind {
    /// The item's noun, as the prompt and the output name it.
    pub(crate) fn noun(self) -> &'static str {
        match self {
            Self::Action => "action",
            Self::Slice => "slice",
        }
    }

    /// The mount lists the app `app` of `manifest` names the item in, by its surfaces: none
    /// when it has no surface that serves the item.
    ///
    /// An action is listed in the `mount_actions!` an API, web or native app's library holds. A
    /// slice is listed in the `mount_slices!` of a sync app that runs a server, which a native
    /// app without a web surface does not, and in the `mount_device_slices!` of a native sync
    /// app.
    pub(crate) fn lists(self, manifest: &Manifest, app: &str) -> Vec<MountList> {
        let has = |surface| manifest.has_surface(app, surface);
        match self {
            Self::Action if has(Surface::Api) || has(Surface::Web) || has(Surface::Native) => {
                vec![MountList::Actions]
            }
            Self::Action => Vec::new(),
            Self::Slice if has(Surface::Sync) => {
                let native = has(Surface::Native);
                let mut lists = Vec::new();
                if has(Surface::Web) || !native {
                    lists.push(MountList::Slices);
                }
                if native {
                    lists.push(MountList::DeviceSlices);
                }
                lists
            }
            Self::Slice => Vec::new(),
        }
    }

    /// The list a server names the item in, as the line printed for an app with no list shows it.
    pub(crate) fn server_list(self) -> MountList {
        match self {
            Self::Action => MountList::Actions,
            Self::Slice => MountList::Slices,
        }
    }
}
