use crate::PushError;
use reqwest::{Request, StatusCode};
use std::future::Future;

/// Posts one request to a push service: where the adapter's tests put a script in place of HTTP.
pub(crate) trait Transport: Send + Sync + 'static {
    /// # Errors
    ///
    /// [`PushError::PrivateAddress`] when the host is not of the public internet.
    fn post(&self, request: Request) -> impl Future<Output = Result<Reply, PushError>> + Send;
}

/// What came of a request.
#[derive(Debug, Clone)]
pub(crate) enum Reply {
    Answer {
        status: StatusCode,
        /// The `Retry-After` header.
        retry_after: Option<String>,
        /// The start of the body, where a push service says why it refuses.
        body: String,
    },
    /// The connection failed or took too long.
    Unreachable,
}
