//! The `Referrer-Policy` an answer is sent with.

use serde::Deserialize;

/// The `Referrer-Policy` a surface sends, or one answer chooses for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReferrerPolicy {
    /// The full URL to this origin, only the origin to another, nothing over a downgrade.
    #[default]
    StrictOriginWhenCrossOrigin,
    /// Only the origin, to every destination.
    Origin,
    /// Nothing at all.
    NoReferrer,
}

impl ReferrerPolicy {
    /// The internal response header by which one answer names its own policy.
    ///
    /// The security-header layer removes it and sends the named policy as that answer's
    /// `Referrer-Policy`; it never reaches the client.
    pub const ANSWER_HEADER: &'static str = "x-fundamental-internal-referrer-policy";

    /// The value this policy has on the wire.
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::StrictOriginWhenCrossOrigin => "strict-origin-when-cross-origin",
            Self::Origin => "origin",
            Self::NoReferrer => "no-referrer",
        }
    }

    /// The policy with this wire value, if it is one this type knows.
    #[must_use]
    pub fn from_token(token: &str) -> Option<Self> {
        [
            Self::StrictOriginWhenCrossOrigin,
            Self::Origin,
            Self::NoReferrer,
        ]
        .into_iter()
        .find(|policy| policy.token() == token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_policy_reads_back_from_its_own_token() {
        for policy in [
            ReferrerPolicy::StrictOriginWhenCrossOrigin,
            ReferrerPolicy::Origin,
            ReferrerPolicy::NoReferrer,
        ] {
            assert_eq!(ReferrerPolicy::from_token(policy.token()), Some(policy));
        }
        assert_eq!(ReferrerPolicy::Origin.token(), "origin");
        assert_eq!(ReferrerPolicy::from_token("unsafe-url"), None);
    }
}
