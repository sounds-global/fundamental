//! [`delete_tuples`]: tuple deletes inside a transaction of any
//! [`Repositories`](fundamental_sql::Repositories).

use fundamental_db::KeyedRepositoryTransaction as _;
use fundamental_sql::RepositoriesTransaction;
use tracing::{Span, instrument};

use super::in_key_order::in_key_order;
use super::relation_tuple_row::RelationTupleRow;
use crate::error::AuthzError;
use crate::tuple::RelationTuple;

/// Removes tuples inside a transaction of any [`Repositories`](fundamental_sql::Repositories),
/// so a row and the authority over it stop existing together or not at all.
///
/// A tuple already gone is not an error, so a retried erasure succeeds; the count actually
/// removed is returned. Rows are taken in ascending tuple-key order, as
/// [`write_tuples`](crate::backend::write_tuples) takes them.
///
/// # Errors
///
/// Returns [`AuthzError`] if the delete fails; the caller rolls back its transaction.
#[instrument(skip(tx, tuples), fields(tuples = tuples.len(), removed))]
pub async fn delete_tuples<T: RepositoriesTransaction>(
    tx: &mut T,
    tuples: &[RelationTuple],
) -> Result<usize, AuthzError> {
    let mut removed = 0_usize;
    for tuple in in_key_order(tuples) {
        // The tuple's own key, as `write_tuples` derives it, so a revocation undoes the same row.
        if tx
            .keyed_rows::<RelationTupleRow>()
            .delete(&tuple.key().as_str().to_owned())
            .await?
        {
            removed += 1;
        }
    }
    Span::current().record("removed", removed);
    Ok(removed)
}
