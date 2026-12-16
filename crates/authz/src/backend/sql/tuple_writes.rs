//! [`write_tuples`] and [`delete_tuples`]: the tuple writes inside a transaction of any
//! [`Repositories`](fundamental_sql::Repositories).

use std::collections::BTreeMap;

use fundamental_db::{KeyedRepositoryTransaction as _, RepositoryTransaction as _};
use fundamental_sql::RepositoriesTransaction;
use tracing::instrument;

use super::relation_tuple_row::RelationTupleRow;
use crate::error::AuthzError;
use crate::tuple::{RelationTuple, TupleKey};

/// Writes tuples inside a transaction of any [`Repositories`](fundamental_sql::Repositories), so
/// a row and the tuple that mirrors it commit together or not at all.
///
/// A function written once over `Repositories` runs on a pool in production and on a memory
/// database in a test, where [`MemoryTupleStore`](crate::backend) over the same database reads
/// the tuples:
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

/// Removes tuples inside a transaction of any [`Repositories`](fundamental_sql::Repositories),
/// so a row and the authority over it stop existing together or not at all.
///
/// A tuple already gone is not an error, so a retried erasure succeeds; the count actually
/// removed is returned. Rows are taken in ascending tuple-key order, as
/// [`write_tuples`] takes them.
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
    tracing::Span::current().record("removed", removed);
    Ok(removed)
}

/// `tuples` in ascending [`TupleKey`] order, each key once and as given last.
///
/// The one order every tuple lock is taken in, so no two can deadlock.
fn in_key_order(tuples: &[RelationTuple]) -> impl Iterator<Item = &RelationTuple> {
    tuples
        .iter()
        .map(|tuple| (tuple.key(), tuple))
        .collect::<BTreeMap<TupleKey, &RelationTuple>>()
        .into_values()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{CaveatName, NamespaceName, RelationName};
    use crate::tuple::{CanonicalId, Caveat, CaveatContext, ObjectRef, SubjectRef};

    fn tuple(object: &str) -> RelationTuple {
        let ns = |n: &str| NamespaceName::new(n).expect("valid namespace");
        let id = |i: &str| CanonicalId::new(i).expect("valid id");
        RelationTuple::new(
            ObjectRef::new(ns("team"), id(object)),
            RelationName::new("member").expect("valid relation"),
            SubjectRef::leaf(ns("user"), id("alice")),
        )
    }

    #[test]
    fn writes_and_revocations_take_their_locks_in_key_order() {
        let given = [tuple("c"), tuple("a"), tuple("b")];
        let keys: Vec<TupleKey> = in_key_order(&given).map(RelationTuple::key).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
        assert_eq!(keys.len(), 3);
    }

    #[test]
    fn a_tuple_given_twice_is_taken_once_as_given_last() {
        let caveated = tuple("a").with_caveat(Caveat::new(
            CaveatName::new("on_duty").expect("valid caveat"),
            CaveatContext::new(),
        ));
        let given = [tuple("a"), caveated.clone()];
        let taken: Vec<&RelationTuple> = in_key_order(&given).collect();
        assert_eq!(taken, vec![&caveated]);
    }
}
