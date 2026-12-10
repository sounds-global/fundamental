//! [`MountInsert`]: what adding an item to an app's mount list came to.

/// What [`MountList::insert`](super::MountList::insert) made of a source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MountInsert {
    /// The source with the item added to the list.
    Added(String),
    /// The source with the item's import added beside its other imports and the item added to
    /// the list by its bare name, as an action is listed.
    Imported(String),
    /// The list already names the item; the source is left as it is.
    AlreadyListed,
    /// The source declares no such list.
    Absent,
    /// The list is no longer a plain braced list, for the reason given.
    Unplain {
        /// Why the list is not edited, as the warning says it.
        why: &'static str,
    },
}
