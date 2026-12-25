//! Rewriting stored values in place: one value of one instance replaced by another, only if it
//! is still the one that was read.
//!
//! What a reseal and an in-place conversion share: both read a batch, work out what each value
//! becomes, and store it with a compare-and-swap inside one write transaction.

use fundamental_core::model::typeql::{Value, check_label};
use tracing::debug;

use crate::entity_ops::count_of;
use crate::{Query, TypeqlError, TypeqlPool, TypeqlResult, TypeqlTransaction};

/// The variable an instance's key is bound to.
const ID: &str = "id";

/// The variable the value a rewrite replaces is bound to.
const OLD: &str = "o";

/// The variable the value a rewrite stores is bound to.
const NEW: &str = "n";

/// Where the values of one field are stored: labels already checked, since they are written
/// into query text.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    /// The label of the entity or relation type whose instances hold them: exactly that type.
    pub(crate) label: &'static str,
    /// The label of the attribute type that keys an instance.
    pub(crate) key: &'static str,
    /// The label of the attribute type the values are stored under.
    pub(crate) attribute: &'static str,
}

/// One stored value, and what it is replaced with.
pub(crate) struct Rewrite {
    /// The key of the instance that holds it.
    pub(crate) key: Value,
    /// The value as it was read.
    pub(crate) old: String,
    /// The value to store in its place.
    pub(crate) new: String,
}

/// Stores every one of `rewrites` whose old value is still the stored one, in one write
/// transaction, and says how many that was.
///
/// A conflict with a concurrent commit runs the batch again, on what is stored by then: a
/// value that was changed meanwhile is no longer its old value, and is left alone.
pub(crate) async fn rewrite(
    pool: &TypeqlPool,
    place: Place,
    rewrites: &[Rewrite],
) -> TypeqlResult<u64> {
    if rewrites.is_empty() {
        return Ok(0);
    }
    pool.transaction(async |tx| {
        let mut rewritten = 0_u64;
        for rewrite in rewrites {
            rewritten += u64::from(swap(tx, place, rewrite).await?);
        }
        Ok(rewritten)
    })
    .await
}

/// Replaces one stored value, if it is still the one that was read.
async fn swap(tx: &TypeqlTransaction, place: Place, rewrite: &Rewrite) -> TypeqlResult<bool> {
    let Place {
        label,
        key,
        attribute,
    } = place;
    let held =
        format!("match $e isa! {label}, has {key} == ${ID}, has {attribute} $old; $old == ${OLD};");
    let still = Query::vetted(format!("{held}\nreduce $c = count;"))
        .bind(ID, rewrite.key.clone())
        .bind(OLD, Value::String(rewrite.old.clone()));
    if count_of(&tx.query(&still).await?.into_rows())? == 0 {
        debug!(
            entity = label,
            attribute, "a stored value was changed before its rewrite; it is left to that write"
        );
        return Ok(false);
    }
    let swap = Query::vetted(format!(
        "{held}\ndelete has $old of $e;\ninsert $e has {attribute} == ${NEW};"
    ))
    .bind(ID, rewrite.key.clone())
    .bind(OLD, Value::String(rewrite.old.clone()))
    .bind(NEW, Value::String(rewrite.new.clone()));
    tx.query(&swap).await?;
    Ok(true)
}

/// `label`, once it is known to be one TypeQL can name: it is about to be written into text.
pub(crate) fn checked(entity: &'static str, label: &'static str) -> TypeqlResult<&'static str> {
    check_label(label).map_err(|refusal| TypeqlError::InvalidModel {
        entity,
        reason: format!("`{label}` cannot be a label: {refusal}"),
    })?;
    Ok(label)
}
