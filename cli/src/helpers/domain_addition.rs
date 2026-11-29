//! [`DomainAddition`]: one thing a command adds to a domain crate that lacked it.

use std::fmt;

use crate::helpers::{DomainCargoFeature, DomainDependency, DomainModule};

/// One thing a command adds to a domain crate so the crate holds what the command needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DomainAddition {
    /// A module, declared in the crate root and given its `mod.rs`.
    Module(DomainModule),
    /// A dependency, or the features an existing one lacked.
    Dependency(DomainDependency),
    /// A Cargo feature, as it is defined.
    Feature(DomainCargoFeature),
}

impl fmt::Display for DomainAddition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Module(module) => write!(f, "the `{}` module", module.name()),
            Self::Dependency(DomainDependency::FundamentalServerOffWasm) => {
                write!(f, "the `fundamental` dependency with `server` off wasm")
            }
            Self::Dependency(dependency) => write!(f, "the `{}` dependency", dependency.name()),
            Self::Feature(feature) => write!(f, "the `{}` feature", feature.name()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_is_named_as_a_module() {
        assert_eq!(
            DomainAddition::Module(DomainModule::Actions).to_string(),
            "the `actions` module"
        );
    }

    #[test]
    fn a_dependency_is_named_as_a_dependency() {
        assert_eq!(
            DomainAddition::Dependency(DomainDependency::Serde).to_string(),
            "the `serde` dependency"
        );
    }

    #[test]
    fn the_server_dependency_says_where_it_applies() {
        assert_eq!(
            DomainAddition::Dependency(DomainDependency::FundamentalServerOffWasm).to_string(),
            "the `fundamental` dependency with `server` off wasm"
        );
    }

    #[test]
    fn a_feature_is_named_as_a_feature() {
        assert_eq!(
            DomainAddition::Feature(DomainCargoFeature::SyncServer).to_string(),
            "the `sync-server` feature"
        );
    }
}
