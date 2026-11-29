//! [`DomainFeature`]: what an added surface asks of the app's dependency on its domain.

/// What became of the feature an added surface needs from the app's domain crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DomainFeature {
    /// The surface serves nothing the domain keeps behind a feature.
    NotNeeded,
    /// The app's manifest already asks the domain for the feature.
    AlreadyAsked,
    /// The app's manifest, edited to ask the domain for the feature.
    Added(String),
    /// The app's manifest has no feature list under the domain's name to add the feature to.
    NoListToEdit,
}
