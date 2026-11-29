//! [`DependencySource`]: what a dependency is taken from outside the workspace's declarations.

/// What a dependency is taken from when the workspace does not declare it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DependencySource {
    /// A crates.io version, with the features that version needs.
    Version(&'static str, &'static [&'static str]),
    /// A git repository.
    Git(&'static str),
}
