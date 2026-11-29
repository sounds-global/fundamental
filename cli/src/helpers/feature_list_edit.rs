//! [`FeatureListEdit`]: what asking one feature list of a crate manifest for an entry came to.

/// What became of an entry a [`CrateManifest`](crate::helpers::CrateManifest) was asked to hold in
/// one of its feature lists: a dependency's `features`, or a crate feature of `[features]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FeatureListEdit {
    /// The entry was inserted first in the list.
    Added,
    /// The list already held the entry; it is left as it is.
    AlreadyListed,
    /// The manifest has no such list to insert the entry in; it is left as it is.
    NoList,
}
