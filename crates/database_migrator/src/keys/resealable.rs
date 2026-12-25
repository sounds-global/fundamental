//! [`Resealable`]: one model's `stale` and `reseal`, without its type.

use std::future::Future;
use std::pin::Pin;

#[cfg(any(feature = "sql", feature = "cql"))]
use fundamental_core::model::{BoundTo, Model};
#[cfg(feature = "cql")]
use fundamental_core::model::{CqlDb, CqlModel};
#[cfg(feature = "sql")]
use fundamental_core::model::{SqlDb, SqlModel};
use fundamental_core::{AnyError, Error};
#[cfg(feature = "cql")]
use fundamental_cql::CqlRepository;
use fundamental_db::migration::{MigrationError, MigrationResult};
use fundamental_db::{ResealOptions, ResealReport};
#[cfg(feature = "sql")]
use fundamental_sql::SqlRepository;
#[cfg(feature = "typeql")]
use fundamental_typeql::TypeqlPool;
#[cfg(feature = "typeql")]
use fundamental_typeql::migration::SealedModel;

/// A future of the keys commands, erased: the repositories' own overflow the compiler's query
/// depth inside a migrate binary's `main`, as its runner's do.
pub(crate) type Sealing<'a, T> = Pin<Box<dyn Future<Output = MigrationResult<T>> + 'a>>;

/// A model with an encrypted field, as the registry of a migrate binary holds it: its
/// repository's `stale` and `reseal`, behind one type for every model and engine.
pub(crate) trait Resealable {
    /// How many stored rows or instances hold a stale value.
    fn stale(&self) -> Sealing<'_, u64>;

    /// Seals every stale value again, in the batches `options` cut.
    fn reseal<'a>(&'a self, options: &'a ResealOptions) -> Sealing<'a, ResealReport>;
}

/// The engine's own error, with its code, as a migrate binary reports it.
fn coded(error: impl Error) -> MigrationError {
    AnyError::from(error).into()
}

/// A YSQL model, through its repository.
#[cfg(feature = "sql")]
pub(crate) struct SqlSealed<M>(pub(crate) SqlRepository<M>);

#[cfg(feature = "sql")]
impl<M> Resealable for SqlSealed<M>
where
    M: BoundTo<SqlDb>
        + SqlModel
        + Model
        + fundamental_sql::FromRow
        + fundamental_sql::ToRow
        + Send
        + Sync,
{
    fn stale(&self) -> Sealing<'_, u64> {
        Box::pin(async move { self.0.stale().await.map_err(coded) })
    }

    fn reseal<'a>(&'a self, options: &'a ResealOptions) -> Sealing<'a, ResealReport> {
        Box::pin(async move { self.0.reseal(options).await.map_err(coded) })
    }
}

/// A YCQL model, through its repository.
#[cfg(feature = "cql")]
pub(crate) struct CqlSealed<M>(pub(crate) CqlRepository<M>);

#[cfg(feature = "cql")]
impl<M> Resealable for CqlSealed<M>
where
    M: BoundTo<CqlDb>
        + CqlModel
        + Model
        + fundamental_cql::ToRow
        + fundamental_cql::FromRow
        + Send
        + Sync,
{
    fn stale(&self) -> Sealing<'_, u64> {
        Box::pin(async move { self.0.stale().await.map_err(coded) })
    }

    fn reseal<'a>(&'a self, options: &'a ResealOptions) -> Sealing<'a, ResealReport> {
        Box::pin(async move { self.0.reseal(options).await.map_err(coded) })
    }
}

/// A TypeDB entity or relation, as its schema lists it.
#[cfg(feature = "typeql")]
pub(crate) struct TypeqlSealed {
    pub(crate) pool: TypeqlPool,
    pub(crate) model: SealedModel,
}

#[cfg(feature = "typeql")]
impl Resealable for TypeqlSealed {
    fn stale(&self) -> Sealing<'_, u64> {
        Box::pin(async move { self.model.stale(&self.pool).await.map_err(coded) })
    }

    fn reseal<'a>(&'a self, options: &'a ResealOptions) -> Sealing<'a, ResealReport> {
        Box::pin(async move {
            let report = self.model.reseal(&self.pool, options).await;
            report.map_err(coded)
        })
    }
}
