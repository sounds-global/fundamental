//! [`SealedModel`]: a registered model that has an encrypted field, without its Rust type.

use std::any::type_name;
use std::fmt::{Debug, Formatter, Result as FmtResult};

use fundamental_core::model::typeql::SealedField;
use fundamental_core::model::{TypeqlEntity, TypeqlRelation};
#[cfg(feature = "encryption")]
use fundamental_db::{ResealOptions, ResealReport};
#[cfg(feature = "encryption")]
use tracing::instrument;

#[cfg(feature = "encryption")]
use crate::reseal_ops::Resealing;
#[cfg(feature = "encryption")]
use crate::{TypeqlPool, TypeqlResult};

/// An entity or a relation of a [`TypeqlSchema`](super::TypeqlSchema) that has an encrypted
/// field, its own or one it inherits: what a key rotation has to reseal.
///
/// It stands for the model without its Rust type, so a program that was given the registry and
/// nothing else, as an app's migrate binary is, can ask every such model what is stale and
/// reseal it. [`TypeqlSchema::sealed_models`](super::TypeqlSchema::sealed_models) lists them.
///
/// As a repository does, it reads the instances of exactly its type: a subtype is a model of
/// its own in the list, and its instances, with the fields they inherit, are reached through
/// it alone. No stored value is read by two models.
#[derive(Clone, Copy)]
pub struct SealedModel {
    label: &'static str,
    type_name: &'static str,
    #[cfg_attr(
        not(feature = "encryption"),
        expect(
            dead_code,
            reason = "read by `stale` and `reseal`, which need the feature"
        )
    )]
    fields: EachSealedField,
}

/// A model's `each_sealed_field`: it hands a visitor every encrypted field an instance holds.
type EachSealedField = fn(&mut dyn FnMut(&SealedField));

impl SealedModel {
    /// The entity `E`, when an instance of it holds an encrypted field.
    pub(crate) fn of_entity<E: TypeqlEntity>() -> Option<Self> {
        Self::holding(E::TYPE.label, type_name::<E>(), E::each_sealed_field)
    }

    /// The relation `R`, when an instance of it holds an encrypted field.
    pub(crate) fn of_relation<R: TypeqlRelation>() -> Option<Self> {
        Self::holding(R::TYPE.label, type_name::<R>(), R::each_sealed_field)
    }

    fn holding(label: &'static str, path: &'static str, fields: EachSealedField) -> Option<Self> {
        let mut sealed = 0_usize;
        fields(&mut |_| sealed += 1);
        (sealed > 0).then(|| Self {
            label,
            type_name: path.rsplit("::").next().unwrap_or(path),
            fields,
        })
    }

    /// The label of its entity or relation type.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        self.label
    }

    /// The name of the Rust type that models it, without its path.
    #[must_use]
    pub const fn type_name(&self) -> &'static str {
        self.type_name
    }

    /// How many stored instances of exactly this type hold at least one stale value, as
    /// [`TypeqlRepository::stale`](crate::TypeqlRepository::stale) counts them.
    ///
    /// # Errors
    /// [`NoKeyManager`](crate::TypeqlError::NoKeyManager) when `pool` has no key manager,
    /// [`Sealed`](crate::TypeqlError::Sealed) when the manager does not hold the key a field
    /// names, or the backend's error.
    #[cfg(feature = "encryption")]
    #[instrument(level = "debug", skip_all, fields(op = "stale", model = self.label))]
    pub async fn stale(&self, pool: &TypeqlPool) -> TypeqlResult<u64> {
        pool.read(async |tx| {
            Resealing::of(self.label, self.fields, tx.sealer())?
                .stale(tx)
                .await
        })
        .await
    }

    /// Seals every stale value of the stored instances of exactly this type again, as
    /// [`TypeqlRepository::reseal`](crate::TypeqlRepository::reseal) does, and reports what it
    /// did.
    ///
    /// # Errors
    /// As [`stale`](Self::stale). The batches committed before an error stay committed.
    #[cfg(feature = "encryption")]
    #[instrument(level = "debug", skip_all, fields(op = "reseal", model = self.label))]
    pub async fn reseal(
        &self,
        pool: &TypeqlPool,
        options: &ResealOptions,
    ) -> TypeqlResult<ResealReport> {
        Resealing::of(self.label, self.fields, pool.sealer())?
            .reseal(pool, options)
            .await
    }
}

impl Debug for SealedModel {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.debug_struct("SealedModel")
            .field("label", &self.label)
            .field("type_name", &self.type_name)
            .finish_non_exhaustive()
    }
}
