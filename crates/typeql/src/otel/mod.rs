//! Tracing spans for TypeDB operations, with OpenTelemetry's database fields.

mod create_query_span;
mod create_transaction_span;
mod record_outcome;

pub use create_query_span::create_query_span;
pub use create_transaction_span::create_transaction_span;
pub use record_outcome::record_outcome;
