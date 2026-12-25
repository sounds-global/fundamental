//! Resealing a model's encrypted values under the keys its fields name today.

use super::{DatabaseResult, ResealOptions, ResealReport};
use fundamental_core::model::{BoundTo, Database};

/// Moves a model's stored encrypted values to the keys its fields name today.
///
/// A stored value is opened with whichever held key its envelope names, so a key is rotated,
/// or a field given another key, without touching what is stored: new writes are sealed under
/// the new key and old values stay under the old one. A value is **stale** when its envelope
/// does not name its field's key id at that key's current version. Nothing rewrites a stale
/// value on its own, and the old key cannot be retired while one is left.
///
/// [`stale`](Self::stale) says how many instances still hold a stale value, and
/// [`reseal`](Self::reseal) rewrites them. Both see soft-deleted instances, whose secrets need
/// the new key like any other.
///
/// A model with no encrypted field has nothing stale, and its reseal does nothing.
pub trait RepositoryReseal<M, D>
where
    M: BoundTo<D> + Send + Sync,
    D: Database,
{
    /// How many stored instances hold at least one stale value. Zero means every old key
    /// version, and every key no field names any more, can be retired for this model.
    ///
    /// Only envelope headers are read: nothing is decrypted.
    fn stale(&self) -> impl Future<Output = DatabaseResult<u64>> + Send;

    /// Seals every stale value again under its field's current key: opened with the held key
    /// its envelope names, sealed for the same instance and field, and stored in place of the
    /// old envelope only if that is still what is stored.
    ///
    /// The run works in batches, as `options` cut them, and can be stopped and run again: a
    /// value that is current is never read twice. A value whose key is not held is counted in
    /// the report and left as it is; so is one that does not open. A value a concurrent write
    /// changed first is left to that write.
    fn reseal(
        &self,
        options: &ResealOptions,
    ) -> impl Future<Output = DatabaseResult<ResealReport>> + Send;
}
