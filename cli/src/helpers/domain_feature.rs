//! [`DomainFeature`]: what asking an app's dependencies on its domains for a feature came to.

/// What became of the feature a command asks of an app's dependencies on its domain crates: an
/// added surface of each of them, a generated event or namespace of the domain it is written
/// into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DomainFeature {
    /// The surface serves nothing a domain keeps behind a feature.
    NotNeeded,
    /// The app's manifest already asks every domain for the feature.
    AlreadyAsked,
    /// The app's manifest was edited to ask every domain for the feature, and is still to be
    /// written.
    Added,
    /// The app's manifest has no feature list under the name of one of the domains to add the
    /// feature to; it is then asked of none.
    NoListToEdit,
}
