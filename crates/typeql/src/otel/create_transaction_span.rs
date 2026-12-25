//! [`create_transaction_span`]: the span a transaction's begin, commit or rollback runs in.

use tracing::field::Empty;
use tracing::{Span, info_span};

/// Creates a tracing span for a TypeDB transaction operation: `begin`, `commit` or `rollback`.
///
/// ```
/// use fundamental_typeql::{create_transaction_span, record_outcome};
///
/// let span = create_transaction_span("commit", "library");
/// record_outcome(&span, false, Some("TYPEQL_005"));
/// ```
#[must_use]
pub fn create_transaction_span(operation: &str, database: &str) -> Span {
    info_span!(
        "db.typeql.transaction",
        db.system = "typedb",
        db.operation = %operation,
        db.name = %database,
        otel.kind = "client",
        otel.status_code = Empty,
        otel.status_message = Empty,
    )
}
