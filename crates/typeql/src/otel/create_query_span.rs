//! [`create_query_span`]: the span one TypeQL query runs in.

use tracing::field::Empty;
use tracing::{Span, info_span};

/// Creates a tracing span for a TypeQL query, with OpenTelemetry's database fields.
///
/// `operation` is the kind of the query (`match`, `insert`, `define`, …) and `database` the
/// database it runs on. The span carries no query text and no value.
///
/// ```
/// use fundamental_typeql::{create_query_span, record_outcome};
///
/// let span = create_query_span("insert", "library");
/// record_outcome(&span, true, None);
/// ```
#[must_use]
pub fn create_query_span(operation: &str, database: &str) -> Span {
    info_span!(
        "db.typeql",
        db.system = "typedb",
        db.operation = %operation,
        db.name = %database,
        otel.kind = "client",
        otel.status_code = Empty,
        otel.status_message = Empty,
    )
}
