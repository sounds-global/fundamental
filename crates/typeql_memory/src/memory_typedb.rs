//! [`MemoryTypedb`]: one TypeDB database inside the test process.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use fundamental_typeql::{TypeqlConnections, TypeqlPool, TypeqlResult, install_tls_provider};
use tracing::instrument;

use crate::MemoryBackend;
use crate::engine::Store;

/// The name a memory pool's database goes by in spans, logs and metrics.
const DATABASE_NAME: &str = "memory";

/// One empty TypeDB database, run by TypeDB's own engine inside this process.
///
/// A clone is the same database. Its directory, in memory where the system has `/dev/shm`, is
/// removed when the last clone, the last pool and the last transaction on it are dropped.
///
/// Two of them share nothing, so every test takes its own:
///
/// ```
/// use fundamental_macros::Entity;
/// use fundamental_typeql_memory::MemoryTypedb;
///
/// #[derive(Entity, Debug, PartialEq)]
/// struct Person {
///     #[entity(id)]
///     id: String,
///     name: String,
/// }
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), fundamental_typeql::TypeqlError> {
/// let pool = MemoryTypedb::new()?.pool();
/// pool.define::<Person>().await?;
///
/// let ada = Person { id: "ada".to_owned(), name: "Ada".to_owned() };
/// let people = pool.repository::<Person>();
/// people.insert(&ada).await?;
///
/// assert_eq!(people.find(&ada.id).await?, Some(ada));
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct MemoryTypedb {
    store: Arc<Store>,
}

impl MemoryTypedb {
    /// Opens a new, empty database in a directory of its own.
    ///
    /// The first one of a process takes about a tenth of a second, each later one about a
    /// hundredth, on the calling thread.
    ///
    /// As opening a connection to a server does, it makes aws-lc-rs the TLS provider of the
    /// process unless the process has one
    /// ([`install_tls_provider`](fundamental_typeql::install_tls_provider)), so whatever a test
    /// does over TLS beside a memory database finds what it finds in production.
    ///
    /// # Errors
    /// The engine's refusal as a [`TypeqlError`](fundamental_typeql::TypeqlError) when it
    /// cannot create the database: no writable directory, or no room in it.
    #[instrument(level = "debug")]
    pub fn new() -> TypeqlResult<Self> {
        install_tls_provider();
        Store::open().map(|store| Self {
            store: Arc::new(store),
        })
    }

    /// A new connection to this database, under the backend seam.
    ///
    /// Each call is a connection of its own, as each
    /// [`DriverBackend::connect`](fundamental_typeql::DriverBackend::connect) is: closing one
    /// leaves the others open.
    #[must_use]
    pub fn backend(&self) -> MemoryBackend {
        MemoryBackend::new(Arc::clone(&self.store))
    }

    /// A pool on a new connection to this database: what repositories, typed queries and
    /// migrations run on.
    #[must_use]
    pub fn pool(&self) -> TypeqlPool {
        TypeqlPool::from_backend(self.backend()).with_database_name(DATABASE_NAME)
    }

    /// The connections of an application under test: a database of its own for the default
    /// connection and for each of `domains`, so every model is routed as it is in production.
    ///
    /// ```
    /// use fundamental_typeql_memory::MemoryTypedb;
    ///
    /// # fn main() -> Result<(), fundamental_typeql::TypeqlError> {
    /// let connections = MemoryTypedb::connections(["billing"])?;
    ///
    /// assert!(connections.pool_for_domain("billing").is_ok());
    /// assert!(connections.pool_for_domain("default").is_ok());
    /// assert!(connections.pool_for_domain("search").is_err());
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// As [`new`](Self::new), for any of the databases.
    pub fn connections<'d>(
        domains: impl IntoIterator<Item = &'d str>,
    ) -> TypeqlResult<TypeqlConnections> {
        let default = Self::new()?.pool();
        let named = domains
            .into_iter()
            .map(|domain| Ok((domain.to_owned(), Self::new()?.pool())))
            .collect::<TypeqlResult<HashMap<_, _>>>()?;
        Ok(TypeqlConnections::new(Some(default), named))
    }
}

/// A database is shared between threads, as the asynchronous seam above it needs.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<MemoryTypedb>();
};

impl fmt::Debug for MemoryTypedb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryTypedb").finish_non_exhaustive()
    }
}
