//! [`FeatureListGrowth`]: how a crate manifest's feature list takes an entry it lacks.

/// How a [`CrateManifest`](crate::helpers::CrateManifest) feature list takes an entry it lacks,
/// and what becomes of a list that is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FeatureListGrowth {
    /// The entry is inserted first in a list the manifest already writes, keeping its layout; a
    /// list that is not there is left so. How a command asks an app's dependencies for a
    /// feature: the developer's manifest is edited only where it already says what it asks.
    FirstInExisting,
    /// The entry is appended, and a list that is not there is written: a crate feature is
    /// declared, a dependency given its `features` (a bare version string promoted to a table).
    /// How a generator fills a manifest it set up itself.
    Appended,
}
