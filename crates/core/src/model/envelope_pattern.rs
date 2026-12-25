//! [`ENVELOPE_PATTERN`]: what every stored ciphertext starts with.

/// What the envelope of every stored ciphertext starts with, as a regular expression: its
/// opening brace, its base64 ciphertext and the name of the member after it.
///
/// Every envelope matches, whatever its key, key version or algorithm, and ordinary text does
/// not. It is the one definition every backend marks an encrypted field with, written in what
/// TypeDB's `@regex` and a YSQL `~` read alike: a TypeDB attribute type carries it as
/// [`SealedField::MARKER`](crate::model::typeql::SealedField::MARKER), and a YSQL column as
/// the check [`SealedColumn`](crate::model::sql::SealedColumn) names.
pub const ENVELOPE_PATTERN: &str = r#"^[{]"ciphertext":"[A-Za-z0-9+/]+={0,2}","key_id":""#;
