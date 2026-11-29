//! [`ExistingDomain`]: what shows that a project already has a domain.

use std::fmt;

/// What shows that a project already has the domain `fun add domain` was asked to add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ExistingDomain {
    /// Something is at the domain's directory, `dir` relative to the workspace root.
    Directory { dir: String },
    /// The root `[workspace.dependencies]` declares the domain's package.
    WorkspaceDependency { package: String },
}

impl fmt::Display for ExistingDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Directory { dir } => write!(f, "{dir}/ is there"),
            Self::WorkspaceDependency { package } => {
                write!(f, "the root [workspace.dependencies] declares `{package}`")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_is_named_as_being_there() {
        let found = ExistingDomain::Directory {
            dir: "domain/shared".to_owned(),
        };
        assert_eq!(found.to_string(), "domain/shared/ is there");
    }

    #[test]
    fn a_workspace_dependency_is_named_by_its_package() {
        let found = ExistingDomain::WorkspaceDependency {
            package: "domain_billing".to_owned(),
        };
        assert_eq!(
            found.to_string(),
            "the root [workspace.dependencies] declares `domain_billing`"
        );
    }
}
