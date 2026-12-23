/// What a [`Limiter`](crate::Limiter) answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum LimitAnswer {
    /// Every rule asked allows the call.
    Allowed,
    /// At least one rule asked refuses the call.
    Refused {
        /// The whole seconds until the first moment every rule asked would allow it; at least one.
        retry_after_secs: u64,
    },
}
