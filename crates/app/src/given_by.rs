//! [`GivenBy`] — who attached a session verifier to an app's web listener.

use std::fmt::{self, Display, Formatter};

use fundamental_core::AnyError;

use crate::AppError;

/// Who attached a session verifier: the app's own builder, or one of its parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GivenBy {
    /// The app's [`App::verifier`](crate::App::verifier).
    App,
    /// A part's [`AppPart::verifier`](crate::AppPart::verifier), named by the part's type.
    Part(&'static str),
}

impl GivenBy {
    /// `source`, wrapped as the failure to build the verifier this giver attaches.
    pub(crate) fn verifier_unbuilt(self, source: AnyError) -> AppError {
        AppError::VerifierUnbuilt {
            given_by: self.to_string(),
            source,
        }
    }
}

impl Display for GivenBy {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::App => f.write_str("the app"),
            Self::Part(name) => write!(f, "the part {name}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_says_it_is_the_app() {
        assert_eq!(GivenBy::App.to_string(), "the app");
    }

    #[test]
    fn a_part_says_its_name() {
        assert_eq!(
            GivenBy::Part("auth::Sessions").to_string(),
            "the part auth::Sessions"
        );
    }
}
