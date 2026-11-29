//! [`DomainFeature`]: what an added surface asks of the app's dependencies on its domains.

/// What became of the feature an added surface needs from each of the app's domain crates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DomainFeature {
    /// The surface serves nothing a domain keeps behind a feature.
    NotNeeded,
    /// The app's manifest already asks every domain for the feature.
    AlreadyAsked,
    /// The app's manifest, edited to ask every domain for the feature.
    Added(String),
    /// The app's manifest has no feature list under the name of one of the domains to add the
    /// feature to; it is then asked of none.
    NoListToEdit,
}
