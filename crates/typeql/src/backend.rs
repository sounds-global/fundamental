//! [`Backend`]: the seam every TypeDB engine plugs in under.

use async_trait::async_trait;

use crate::{BackendTransaction, BeginOptions, TransactionKind, TypeqlResult};

/// One TypeDB database, as everything above it sees it: a place to open transactions.
///
/// The pool, the transactions and the repositories of this crate are written against this
/// trait and [`BackendTransaction`] alone. TypeQL text and bound values go in, rows or JSON
/// documents come out, and no engine's own type crosses. [`DriverBackend`](crate::DriverBackend)
/// implements it over the official driver; a test engine implements it in process.
///
/// Object-safe on purpose (`dyn`, not a generic): which engine a pool runs on is decided when
/// the process starts, and a pool handle that carried the engine as a type parameter would
/// put it in every signature that takes a pool.
#[async_trait]
pub trait Backend: Send + Sync + 'static {
    /// Opens a transaction of `kind`, under the limits of `options`.
    ///
    /// A limit `options` leaves `None` is the backend's own. A backend that cannot honour a
    /// limit it is given refuses the transaction; it never ignores the limit.
    ///
    /// # Errors
    /// A [`TypeqlError`](crate::TypeqlError) when the database cannot be reached, or the
    /// schema lock a `kind` needs is held.
    async fn begin(
        &self,
        kind: TransactionKind,
        options: &BeginOptions,
    ) -> TypeqlResult<Box<dyn BackendTransaction>>;

    /// Proves the database answers, with the cheapest round trip the engine has.
    ///
    /// # Errors
    /// A [`TypeqlError`](crate::TypeqlError) when it does not.
    async fn ping(&self) -> TypeqlResult<()>;

    /// The database's whole schema as TypeQL text: one `define` query declaring every type
    /// and every function, or an empty string when nothing is declared.
    ///
    /// The text is read outside any transaction, so it is the schema as last committed. It is
    /// what [`live_schema`](crate::migration::live_schema) parses, so an engine may write it
    /// in any layout the TypeQL grammar accepts.
    ///
    /// # Errors
    /// A [`TypeqlError`](crate::TypeqlError) when the database cannot be asked.
    async fn schema(&self) -> TypeqlResult<String>;

    /// Releases what the backend holds. Transactions begun afterwards fail. The default does
    /// nothing, for an engine that holds nothing to release.
    async fn close(&self) {}
}
