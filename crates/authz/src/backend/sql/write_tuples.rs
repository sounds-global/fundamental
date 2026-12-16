//! [`write_tuples`]: tuple writes inside a transaction of any
//! [`Repositories`](fundamental_sql::Repositories).

use fundamental_db::RepositoryTransaction as _;
use fundamental_sql::RepositoriesTransaction;
use tracing::instrument;

use super::in_key_order::in_key_order;
use super::relation_tuple_row::RelationTupleRow;
use crate::error::AuthzError;
use crate::tuple::RelationTuple;

/// Writes tuples inside a transaction of any [`Repositories`](fundamental_sql::Repositories), so
/// a row and the tuple that mirrors it commit together or not at all.
///
/// A function written once over `Repositories` runs on a pool in production and on a memory
/// database in a test, where a `MemoryTupleStore` over the same database reads the tuples:
///
/// ```rust
/// use fundamental_authz::AuthzError;
/// use fundamental_authz::backend::write_tuples;
/// use fundamental_authz::tuple::RelationTuple;
/// use fundamental_db::{IsolationLevel, RepositoryTransaction as _};
/// use fundamental_sql::{Repositories, RepositoriesTransaction as _};
/// use uuid::Uuid;
///
/// #[derive(Clone, fundamental_macros::Model)]
/// #[model(sql, table = "documents")]
/// struct Document {
///     #[model(id)]
///     id: Uuid,
///     title: String,
/// }
///
/// // Both the row and its owner's tuple are written, or neither is.
/// async fn create<R: Repositories>(
///     rows: &R,
///     document: &Document,
///     owner: &RelationTuple,
/// ) -> Result<(), AuthzError> {
///     rows.transaction(IsolationLevel::Serializable, async |tx| {
///         tx.rows::<Document>().insert(document).await?;
///         write_tuples(tx, std::slice::from_ref(owner)).await
///     })
///     .await
/// }
/// ```
///
/// On a [`SqlTransaction`](fundamental_sql::SqlTransaction) this is
/// [`SqlTupleStore::write_in`](crate::backend::SqlTupleStore::write_in): one statement per row
/// in ascending tuple-key order, a tuple given twice written once as given last. It returns no
/// zookie: the write has no commit timestamp until the caller commits.
///
/// # Errors
///
/// Returns [`AuthzError`] if a tuple cannot be encoded or the upsert fails; the caller rolls
/// back its transaction.
#[instrument(skip(tx, tuples), fields(tuples = tuples.len()))]
pub async fn write_tuples<T: RepositoriesTransaction>(
    tx: &mut T,
    tuples: &[RelationTuple],
) -> Result<(), AuthzError> {
    for tuple in in_key_order(tuples) {
        // The same conversion as `TupleStore::write`, so the tuple key cannot differ.
        tx.rows::<RelationTupleRow>()
            .upsert(&RelationTupleRow::from_tuple(tuple)?)
            .await?;
    }
    Ok(())
}
