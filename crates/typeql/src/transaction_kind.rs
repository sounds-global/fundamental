//! [`TransactionKind`]: what a transaction may do.

use core::fmt;

/// What a TypeDB transaction may do, chosen when it is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransactionKind {
    /// Reads data and schema; writes nothing.
    Read,
    /// Reads and writes data.
    Write,
    /// Reads and writes data and schema. One at a time per database: it holds the schema lock.
    Schema,
}

impl TransactionKind {
    /// The kind's name, as logs and errors spell it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Schema => "schema",
        }
    }
}

impl fmt::Display for TransactionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_written_in_lower_case() {
        assert_eq!(TransactionKind::Read.to_string(), "read");
        assert_eq!(TransactionKind::Write.to_string(), "write");
        assert_eq!(TransactionKind::Schema.as_str(), "schema");
    }
}
