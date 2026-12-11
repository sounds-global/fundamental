//! [`MountInsert`]: what adding an item to an app's mount list came to.

/// What [`MountList::insert`](super::MountList::insert) made of a source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MountInsert {
    /// The source with the item added to the list.
    Added(String),
    /// The source with the item's import added beside its other imports and the item added to
    /// the list by its bare name, as an action is listed.
    Imported {
        /// The edited source.
        source: String,
        /// The `use` line added.
        import: String,
    },
    /// The list already names the item; the source is left as it is.
    AlreadyListed,
    /// The list names an item it lists by its bare name by its path instead, as an older `fun`
    /// wrote it; the source is left as it is.
    ListedByPath,
    /// The file already imports or lists a different item under the bare name the item would be
    /// listed by; the source is left as it is, since a second import of the name would clash.
    NameTaken,
    /// The file does not parse as Rust, so what it imports is unknown; the source is left as it
    /// is.
    Unparsed {
        /// Why the list is not edited, as the warning says it: where the parse failed, and why.
        why: String,
    },
    /// The source declares no such list.
    Absent,
    /// The list is no longer a plain braced list, for the reason given.
    Unplain {
        /// Why the list is not edited, as the warning says it.
        why: &'static str,
    },
}
