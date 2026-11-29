//! [`MessagesPart`]: one part of a domain crate's messages that [`DomainMessages`] writes.
//!
//! [`DomainMessages`]: crate::helpers::DomainMessages

use std::fmt;

use crate::helpers::DomainMessages;

/// One part of a domain crate that holds and builds its messages, as
/// [`DomainMessages::lacking`] finds it missing and [`DomainMessages::add`] writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MessagesPart {
    /// The messages directory, `locales/en/` with the source language's file.
    Directory,
    /// The `build.rs` that builds the messages.
    BuildScript,
    /// The `messages!()` line in the crate root that declares the typed messages module `m`.
    Module,
}

impl fmt::Display for MessagesPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Directory => write!(
                f,
                "the messages directory `locales/{}/{}`",
                DomainMessages::SOURCE_LANGUAGE,
                DomainMessages::SOURCE_FILE
            ),
            Self::BuildScript => write!(f, "the `build.rs` that builds its messages"),
            Self::Module => write!(f, "the messages module `m`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_directory_is_named_by_its_source_file() {
        assert_eq!(
            MessagesPart::Directory.to_string(),
            "the messages directory `locales/en/messages.mf2`"
        );
    }

    #[test]
    fn the_build_script_says_what_it_builds() {
        assert_eq!(
            MessagesPart::BuildScript.to_string(),
            "the `build.rs` that builds its messages"
        );
    }

    #[test]
    fn the_module_is_named_by_its_path() {
        assert_eq!(MessagesPart::Module.to_string(), "the messages module `m`");
    }
}
