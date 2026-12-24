//! Transaction configuration options.

use super::IsolationLevel;

/// Options for transaction behavior, at one of an engine's own isolation levels `I`.
///
/// `I` is the engine's [`Transactional::Isolation`](super::Transactional::Isolation), and
/// [`IsolationLevel`], the SQL wire's, when it is left out. Not [`Default`], so the isolation
/// level is always stated.
#[derive(Debug, Clone)]
pub struct TransactionOptions<I = IsolationLevel> {
    /// The isolation level.
    pub isolation_level: I,
    /// Whether the transaction is read-only.
    pub read_only: bool,
    /// Whether to use a deferrable transaction (PostgreSQL wire).
    pub deferrable: bool,
    /// Transaction timeout in milliseconds.
    pub timeout_ms: Option<u64>,
}

impl<I> TransactionOptions<I> {
    /// Creates transaction options at `level`.
    #[must_use]
    pub fn new(level: I) -> Self {
        Self {
            isolation_level: level,
            read_only: false,
            deferrable: false,
            timeout_ms: None,
        }
    }

    /// Sets the isolation level.
    #[must_use]
    pub fn isolation_level(mut self, level: I) -> Self {
        self.isolation_level = level;
        self
    }

    /// Sets the transaction as read-only.
    #[must_use]
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    /// Sets a timeout.
    #[must_use]
    pub fn timeout(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = Some(timeout_ms);
        self
    }
}

impl TransactionOptions<IsolationLevel> {
    /// Sets the transaction as deferrable.
    ///
    /// Offered at the SQL wire's levels alone: no other engine has a deferrable transaction.
    #[must_use]
    pub fn deferrable(mut self) -> Self {
        self.deferrable = true;
        self
    }
}
