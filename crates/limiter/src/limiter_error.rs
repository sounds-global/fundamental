use fundamental_core::AnyError;
use fundamental_macros::Error;

/// Why a rule could not be made, or a limiter could not answer or clean up; never holds a subject.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum LimiterError {
    /// A rule that could never work.
    #[error(
        code = "LIMITER_001",
        message = "A limit is not valid",
        developer_message = "limit rule `{name}`: {problem}",
        status = 500
    )]
    InvalidRule {
        /// The rule's name.
        name: &'static str,
        /// What is wrong with it.
        problem: &'static str,
    },

    /// The limiter was asked no rule, which would allow every call.
    #[error(
        code = "LIMITER_002",
        message = "This cannot be checked right now",
        developer_message = "the limiter was asked no rule",
        status = 500
    )]
    NoRules,

    /// The store did not count, so the call is not known to be allowed.
    #[error(
        code = "LIMITER_003",
        message = "This cannot be checked right now. Try again shortly",
        developer_message = "the store did not count for limit rule `{rule}`: {cause}",
        status = 503,
        retryable
    )]
    StoreFailed {
        /// The rule being counted.
        rule: &'static str,
        /// The store's own error.
        #[source]
        cause: AnyError,
    },

    /// The store did not remove the ended counters; the next clean-up can.
    #[error(
        code = "LIMITER_004",
        message = "The clean-up did not finish. Try again shortly",
        developer_message = "the store did not remove ended limit counters: {cause}",
        status = 503,
        retryable
    )]
    CleanUpFailed {
        /// The store's own error.
        #[source]
        cause: AnyError,
    },
}
