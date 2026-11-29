//! [`DomainDependency`]: a dependency a domain crate takes for the code it holds.

use crate::helpers::{DependencySource, DependencyTable, quoted_list};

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
    /// `fundamental` with `messages`, whose `messages!()` declares the typed messages module.
    /// It stands in for [`Self::Fundamental`], so a crate lists `fundamental` once.
    FundamentalMessages,
    /// `serde`, which models and an action's request and response types derive.
    Serde,
    /// `fundamental` with `server` off the browser target, where `#[action]` routes are built.
    FundamentalServerOffWasm,
    /// `fundamental_messages_build`, which the build script turns `locales/` into the messages
    /// module with.
    MessagesBuild,
}

impl DomainDependency {
    /// The dependency's key in its table.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Fundamental | Self::FundamentalMessages | Self::FundamentalServerOffWasm => {
                "fundamental"
            }
            Self::Serde => "serde",
            Self::MessagesBuild => "fundamental_messages_build",
        }
    }

    /// The table of the crate's manifest it is listed in.
    pub(crate) const fn table(self) -> DependencyTable {
        match self {
            Self::Fundamental | Self::FundamentalMessages | Self::Serde => {
                DependencyTable::Everywhere
            }
            Self::FundamentalServerOffWasm => DependencyTable::OffWasm,
            Self::MessagesBuild => DependencyTable::Build,
        }
    }

    /// The features it enables.
    pub(crate) const fn features(self) -> &'static [&'static str] {
        match self {
            Self::Fundamental | Self::Serde | Self::MessagesBuild => &[],
            Self::FundamentalMessages => &["messages"],
            Self::FundamentalServerOffWasm => &["server"],
        }
    }

    /// Its version when the workspace does not declare it: a version, or a git source.
    pub(crate) const fn source(self) -> DependencySource {
        match self {
            Self::Fundamental
            | Self::FundamentalMessages
            | Self::FundamentalServerOffWasm
            | Self::MessagesBuild => DependencySource::Git(FUNDAMENTAL_GIT),
            Self::Serde => DependencySource::Version("1", &["derive"]),
        }
    }

    /// Whether the workspace `fun new` scaffolds declares it: every dependency but the build
    /// script's, which a project needs only once a domain holds messages.
    pub(crate) const fn is_declared_by_scaffolded_workspace(self) -> bool {
        !matches!(self, Self::MessagesBuild)
    }

    /// Its line in a domain crate `fun` scaffolds: through the workspace when the scaffolded
    /// workspace declares it (`serde = { workspace = true }`), from the framework's git
    /// repository otherwise (`fundamental_messages_build = { git = "…" }`), the one source an
    /// undeclared dependency has.
    pub(crate) fn line(self) -> String {
        let mut fields = vec![if self.is_declared_by_scaffolded_workspace() {
            "workspace = true".to_owned()
        } else {
            format!("git = \"{FUNDAMENTAL_GIT}\"")
        }];
        let features = self.features();
        if !features.is_empty() {
            fields.push(format!("features = [{}]", quoted_list(features)));
        }
        format!("{} = {{ {} }}", self.name(), fields.join(", "))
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
    fn the_build_script_s_dependency_is_taken_from_the_framework_s_git_repository() {
        assert_eq!(
            DomainDependency::MessagesBuild.line(),
            format!("fundamental_messages_build = {{ git = \"{FUNDAMENTAL_GIT}\" }}")
        );
    }

    #[test]
    fn every_dependency_the_scaffolded_workspace_does_not_declare_comes_from_the_framework_s_git() {
        for dependency in [
            DomainDependency::Fundamental,
            DomainDependency::FundamentalMessages,
            DomainDependency::Serde,
            DomainDependency::FundamentalServerOffWasm,
            DomainDependency::MessagesBuild,
        ] {
            if !dependency.is_declared_by_scaffolded_workspace() {
                assert_eq!(
                    dependency.source(),
                    DependencySource::Git(FUNDAMENTAL_GIT),
                    "{dependency:?}"
                );
            }
        }
    }

    #[test]
    fn the_build_script_s_dependency_lies_in_the_build_dependencies() {
        assert_eq!(
            DomainDependency::MessagesBuild.table(),
            DependencyTable::Build
        );
    }

    #[test]
    fn the_messages_dependency_is_fundamental_with_messages() {
        assert_eq!(
            DomainDependency::FundamentalMessages.line(),
            "fundamental = { workspace = true, features = [\"messages\"] }"
        );
    }

    #[test]
    fn only_the_server_dependency_lies_off_wasm() {
        assert_eq!(
            DomainDependency::FundamentalServerOffWasm.table(),
            DependencyTable::OffWasm
        );
        assert_eq!(
            DomainDependency::Fundamental.table(),
            DependencyTable::Everywhere
        );
    }
}
