//! The [`QueryExecutor`] trait.
//!
//! Every method that takes a pinned or unpinned query requires a [`LeadingKeyAddressed`]
//! witness, so a query that cannot address a row never reaches a database by accident. A read
//! meant to span every leading key says so by name: [`QueryExecutor::execute_across_leading_keys`]
//! and its two siblings. No write does.

use core::any::type_name;

use super::{FilterValue, QueryBuilder};
use crate::DatabaseResult;
use fundamental_core::model::{BoundTo, Database, LeadingKeyAddressed, Satisfied};
use tracing::{Instrument as _, debug_span};

/// Trait for executing queries.
///
/// Implemented by each backend driver.
pub trait QueryExecutor<M, D>: Send + Sync
where
    M: BoundTo<D> + Send + Sync,
    D: Database,
{
    /// Executes the query and returns all matching models.
    fn execute<State>(
        &self,
        query: &QueryBuilder<M, D, State>,
    ) -> impl Future<Output = DatabaseResult<Vec<M>>> + Send
    where
        LeadingKeyAddressed<M, D, State>: Satisfied;

    /// Executes the query and returns the first matching model.
    fn execute_one<State>(
        &self,
        query: &QueryBuilder<M, D, State>,
    ) -> impl Future<Output = DatabaseResult<Option<M>>> + Send
    where
        LeadingKeyAddressed<M, D, State>: Satisfied;

    /// Executes the query and returns the count of matching models.
    fn count<State>(
        &self,
        query: &QueryBuilder<M, D, State>,
    ) -> impl Future<Output = DatabaseResult<u64>> + Send
    where
        LeadingKeyAddressed<M, D, State>: Satisfied;

    /// Returns all matching models of **every** leading key, such as every tenant's rows.
    ///
    /// For a reader who may see them all, such as staff or a background job: on a composite-key
    /// model the database reads every value of the leading column, so keep it off a tenant's own
    /// request path, where [`QueryBuilder::pin_key`] belongs.
    ///
    /// # Errors
    ///
    /// Returns what [`execute`](Self::execute) returns.
    fn execute_across_leading_keys(
        &self,
        query: &QueryBuilder<M, D>,
    ) -> impl Future<Output = DatabaseResult<Vec<M>>> + Send {
        let every = query.addressing_every_leading_key();
        let span = debug_span!("across_leading_keys", model = type_name::<M>());
        async move { self.execute(&every).await }.instrument(span)
    }

    /// Returns the first matching model of every leading key, such as a row found by the rest of
    /// its key.
    ///
    /// # Errors
    ///
    /// Returns what [`execute_one`](Self::execute_one) returns.
    fn execute_one_across_leading_keys(
        &self,
        query: &QueryBuilder<M, D>,
    ) -> impl Future<Output = DatabaseResult<Option<M>>> + Send {
        let every = query.addressing_every_leading_key();
        let span = debug_span!("across_leading_keys", model = type_name::<M>());
        async move { self.execute_one(&every).await }.instrument(span)
    }

    /// Returns the count of matching models of every leading key.
    ///
    /// # Errors
    ///
    /// Returns what [`count`](Self::count) returns.
    fn count_across_leading_keys(
        &self,
        query: &QueryBuilder<M, D>,
    ) -> impl Future<Output = DatabaseResult<u64>> + Send {
        let every = query.addressing_every_leading_key();
        let span = debug_span!("across_leading_keys", model = type_name::<M>());
        async move { self.count(&every).await }.instrument(span)
    }

    /// Executes a delete based on the query filters.
    fn delete_where<State>(
        &self,
        query: &QueryBuilder<M, D, State>,
    ) -> impl Future<Output = DatabaseResult<u64>> + Send
    where
        LeadingKeyAddressed<M, D, State>: Satisfied;

    /// Executes an update based on the query filters.
    fn update_where<State>(
        &self,
        query: &QueryBuilder<M, D, State>,
        updates: &[(String, FilterValue)],
    ) -> impl Future<Output = DatabaseResult<u64>> + Send
    where
        LeadingKeyAddressed<M, D, State>: Satisfied;
}
