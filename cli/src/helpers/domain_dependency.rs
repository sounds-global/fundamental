//! [`DomainDependency`]: a dependency a domain crate takes for the code it holds.

use crate::helpers::DependencySource;

/// Where `fun` points a project's `fundamental` when its workspace does not declare one.
pub(crate) const FUNDAMENTAL_GIT: &str = "https://github.com/sounds-global/fundamental";

/// The `cfg` of the dependency table a domain crate builds off the browser target with.
pub(crate) const OFF_WASM: &str = "cfg(not(target_arch = \"wasm32\"))";

/// A dependency of a domain crate, and the one place its line is spelled, so `fun new` and every
/// command that adds one to an existing domain write it alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum DomainDependency {
    /// `fundamental`, the framework the domain's derives and attributes come from.
    Fundamental,
    /// `serde`, which models and an action's request and response types derive.
    Serde,
    /// `fundamental` with `server` off the browser target, where `#[action]` routes are built.
    FundamentalServerOffWasm,
}

impl DomainDependency {
    /// The dependency's key in its table.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Fundamental | Self::FundamentalServerOffWasm => "fundamental",
            Self::Serde => "serde",
        }
    }

    /// Whether it lies in the table of the [`OFF_WASM`] target rather than `[dependencies]`.
    pub(crate) const fn is_off_wasm(self) -> bool {
        matches!(self, Self::FundamentalServerOffWasm)
    }

    /// The features it enables.
    pub(crate) const fn features(self) -> &'static [&'static str] {
        match self {
            Self::Fundamental | Self::Serde => &[],
            Self::FundamentalServerOffWasm => &["server"],
        }
    }

    /// Its version when the workspace does not declare it: a version, or a git source.
    pub(crate) const fn source(self) -> DependencySource {
        match self {
            Self::Fundamental | Self::FundamentalServerOffWasm => {
                DependencySource::Git(FUNDAMENTAL_GIT)
            }
            Self::Serde => DependencySource::Version("1", &["derive"]),
        }
    }

    /// Its line in a domain crate of a workspace that declares it: `serde = { workspace = true }`.
    pub(crate) fn line(self) -> String {
        let features = self.features();
        if features.is_empty() {
            return format!("{} = {{ workspace = true }}", self.name());
        }
        let quoted: Vec<String> = features.iter().map(|f| format!("\"{f}\"")).collect();
        format!(
            "{} = {{ workspace = true, features = [{}] }}",
            self.name(),
            quoted.join(", ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dependency_with_no_features_is_one_workspace_line() {
        assert_eq!(
            DomainDependency::Serde.line(),
            "serde = { workspace = true }"
        );
    }

    #[test]
    fn the_server_dependency_off_wasm_names_its_feature() {
        assert_eq!(
            DomainDependency::FundamentalServerOffWasm.line(),
            "fundamental = { workspace = true, features = [\"server\"] }"
        );
    }

    #[test]
    fn only_the_server_dependency_lies_off_wasm() {
        assert!(DomainDependency::FundamentalServerOffWasm.is_off_wasm());
        assert!(!DomainDependency::Fundamental.is_off_wasm());
    }
}
