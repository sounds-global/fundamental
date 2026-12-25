//! [`record_outcome`]: how an operation ended, on its span.

use tracing::Span;

/// Records the outcome of an operation on a span made by
/// [`create_query_span`](crate::create_query_span) or
/// [`create_transaction_span`](crate::create_transaction_span).
///
/// This crate passes an error's stable code as `error_message`, never its text: the server's
/// account of a refusal can quote the value it refused.
pub fn record_outcome(span: &Span, success: bool, error_message: Option<&str>) {
    if success {
        span.record("otel.status_code", "OK");
    } else {
        span.record("otel.status_code", "ERROR");
        if let Some(message) = error_message {
            span.record("otel.status_message", message);
        }
    }
}
