use fundamental_core::Error as _;
use fundamental_macros::Error;
use typedb_error::TypeDBError;

/// Why the engine, or this crate around it, refused an operation.
///
/// [`code`](Self::code) is what a test asserts: the engine's own code for the root cause, such
/// as `CNT9` for a duplicate key, which is the code a TypeDB server sends for the same failure.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum MemoryError {
    /// The engine refused the query, the commit or the read.
    #[error(code = "TYPEQL_MEMORY_001", message = "{message}", status = 500)]
    Engine {
        /// The code of the root cause, e.g. `CNT9`: what a server sends as the error's code.
        code: String,
        /// The engine component the root cause belongs to, e.g. `Constraint`.
        domain: String,
        /// The root cause as the engine words it, opening with its code in brackets.
        message: String,
        /// Every code from the outermost error down to the root cause.
        chain: Vec<String>,
        /// Every error as the engine words it, root cause first: a server's stack trace.
        trace: Vec<String>,
    },

    /// The transaction is of the wrong kind for the operation, as a server's transaction
    /// service answers it.
    #[error(
        code = "TYPEQL_MEMORY_002",
        message = "[{code}] {message}",
        status = 500
    )]
    Refused {
        /// The transaction service's code, e.g. `TSV9` for a write in a read transaction.
        code: &'static str,
        /// The transaction service's own sentence.
        message: &'static str,
    },

    /// The transaction was closed by an earlier failure and takes no further operation.
    #[error(
        code = "TYPEQL_MEMORY_003",
        message = "the transaction is closed: {reason}",
        status = 500
    )]
    Closed {
        /// What closed it.
        reason: String,
    },

    /// A value is of a type [`Value`](fundamental_core::model::typeql::Value) cannot hold yet.
    #[error(
        code = "TYPEQL_MEMORY_004",
        message = "a {value_type} cannot cross this API yet",
        status = 500
    )]
    UnsupportedValue {
        /// The TypeQL value type, or what else was met, e.g. `decimal`.
        value_type: String,
    },
}

impl MemoryError {
    /// The code a test asserts: the engine's root code (`CNT9`), the transaction service's
    /// (`TSV9`), `TSV12` for a closed transaction, else this crate's own.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            Self::Engine { code, .. } => code,
            Self::Refused { code, .. } => code,
            Self::Closed { .. } => "TSV12",
            Self::UnsupportedValue { .. } => self.error_code(),
        }
    }

    /// Every engine code from the outermost error down to the root cause; empty when the
    /// engine was not the one refusing.
    #[must_use]
    pub fn chain(&self) -> &[String] {
        match self {
            Self::Engine { chain, .. } => chain,
            _ => &[],
        }
    }

    /// An engine error, with its root cause's code and the whole chain above it.
    pub(crate) fn engine<E: TypeDBError + Sync>(error: &E) -> Self {
        let mut chain = vec![error.code().to_owned()];
        let mut current: &(dyn TypeDBError + Sync) = error;
        while let Some(source) = current.source_typedb_error() {
            chain.push(source.code().to_owned());
            current = source;
        }
        Self::Engine {
            code: current.code().to_owned(),
            domain: current.component().to_owned(),
            message: current.format_code_and_description(),
            chain,
            trace: error.stack_trace(),
        }
    }

    /// A value of a type that has no place in this crate's answers yet.
    pub(crate) fn unsupported(value_type: &str) -> Self {
        Self::UnsupportedValue {
            value_type: value_type.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_reports_the_transaction_service_code() {
        let error = MemoryError::Refused {
            code: "TSV9",
            message: "no",
        };
        assert_eq!(error.code(), "TSV9");
        assert!(error.chain().is_empty());
        assert_eq!(error.to_string(), "[TSV9] no");
    }

    #[test]
    fn a_closed_transaction_reports_the_no_open_transaction_code() {
        let error = MemoryError::Closed {
            reason: "a write failed".into(),
        };
        assert_eq!(error.code(), "TSV12");
        assert_eq!(error.error_code(), "TYPEQL_MEMORY_003");
    }

    #[test]
    fn an_unsupported_value_names_its_type() {
        let error = MemoryError::unsupported("decimal");
        assert_eq!(error.code(), "TYPEQL_MEMORY_004");
        assert_eq!(error.to_string(), "a decimal cannot cross this API yet");
    }
}
