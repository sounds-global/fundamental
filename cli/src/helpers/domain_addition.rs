//! [`DomainAddition`]: one thing a command adds to a domain crate that lacked it.

use std::fmt;

use tracing::info;

use crate::helpers::{DomainCargoFeature, DomainDependency, DomainModule};
use crate::ui::Ui;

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

impl DomainAddition {
    /// Logs that the addition was made to the domain crate `package`, and tells the developer on
    /// `ui`, in one line: added the `models` module to domain_shop.
    pub(crate) fn report(self, ui: &Ui, package: &str) {
        info!(package, addition = %self, "added to the domain crate");
        ui.status(format!("added {self} to {package}"));
    }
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
    use crate::helpers::logged;

    #[test]
    fn a_report_is_logged_with_the_package_and_the_addition() {
        let ((), logs) = logged(|| {
            DomainAddition::Module(DomainModule::Models).report(&Ui::new(true), "domain_shop");
        });
        assert!(
            logs.contains("added to the domain crate")
                && logs.contains("package=\"domain_shop\"")
                && logs.contains("addition=the `models` module"),
            "{logs}"
        );
    }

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
