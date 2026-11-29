//! [`DomainContentHome`]: where the code of a kind of domain code lives in a domain crate.

use crate::helpers::{DomainMessages, DomainModule};

/// Where the code a [`DomainContent`](crate::helpers::DomainContent) brings lives: a module
/// under `src/`, or the crate's messages, whose module the build generates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DomainContentHome {
    /// A module under `src/`, declared in the crate root and given its `mod.rs`.
    Module(DomainModule),
    /// The crate's messages: the parts [`DomainMessages`] writes, and the module `m` the build
    /// generates from them.
    Messages,
}

impl DomainContentHome {
    /// The lines the crate root declares it with, each ending in a newline.
    pub(crate) fn root_lines(self) -> String {
        match self {
            Self::Module(module) => module.root_lines(),
            Self::Messages => DomainMessages::root_lines(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_is_declared_by_its_own_lines() {
        assert_eq!(
            DomainContentHome::Module(DomainModule::Models).root_lines(),
            DomainModule::Models.root_lines()
        );
    }

    #[test]
    fn the_messages_are_declared_by_the_messages_macro() {
        assert_eq!(
            DomainContentHome::Messages.root_lines(),
            "fundamental::messages::messages!();\n"
        );
    }
}
