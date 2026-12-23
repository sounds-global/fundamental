use fundamental_encryption::KeyPurpose;

/// The keyring purpose a subject is digested under before it reaches a store.
///
/// Only the current version counts, so rotating the key starts every counter afresh.
#[derive(Debug, Clone, Copy)]
pub enum LimitSubjectKey {}

impl KeyPurpose for LimitSubjectKey {
    const NAME: &'static str = "fundamental.limiter-subject.v1";
    const MAX_PLAINTEXT_LEN: usize = 0;
}
