use crate::TenantId;
use chrono::{DateTime, Utc};
use std::borrow::Cow;

/// An outbox row that says a document changed. The app implements it on the row's model, which
/// it writes in the transaction that changes the document.
///
/// The row holds nothing of the document itself: the [`IndexRelay`](crate::IndexRelay) reads
/// that when it relays the row.
pub trait IndexChange {
    /// The name of the document's kind.
    fn kind(&self) -> &str;

    /// The document's id.
    fn document_id(&self) -> Cow<'_, str>;

    /// The tenant the document belongs to after the change.
    fn tenant(&self) -> TenantId;

    /// Sets the column that says the row was relayed, so it is no longer pending.
    fn mark_relayed(&mut self, at: DateTime<Utc>);
}
