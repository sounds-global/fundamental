use fundamental_encryption::KeyedTag;

use crate::LimitSubjectKey;

/// Which counter a [`LimitStore`](crate::LimitStore) adds to: one rule, subject and window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LimitCounter {
    /// The rule's name.
    pub rule: &'static str,
    /// The subject's digest, keyed and mixed with the rule's name; never the subject.
    ///
    /// A table keys on its [`as_bytes`](KeyedTag::as_bytes); its `Debug` shows no digest.
    pub subject: KeyedTag<LimitSubjectKey>,
    /// The first second after the window, since the Unix epoch.
    pub window_ends_at: i64,
}
