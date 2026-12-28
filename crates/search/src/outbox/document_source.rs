use crate::{SearchDocument, TenantId};
use fundamental_core::AnyError;
use std::future::Future;
use std::pin::Pin;

/// Where the documents of one kind come from: the app's own data, read as it is now.
pub trait DocumentSource: Send + Sync + 'static {
    /// The document `id` as it is now, or nothing when it is gone.
    ///
    /// # Errors
    ///
    /// Why the app's data cannot be read; it is recorded on the outbox row, so it names no text
    /// of the document.
    fn load(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<Option<SearchDocument>, AnyError>> + Send;

    /// At most `limit` ids of the documents of `tenant`, in an order that stays the same, from
    /// the one that follows `after`; none when there are no more.
    ///
    /// # Errors
    ///
    /// Why the app's data cannot be read.
    fn page(
        &self,
        tenant: &TenantId,
        after: Option<&str>,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<String>, AnyError>> + Send;
}

type Answer<'a, T> = Pin<Box<dyn Future<Output = Result<T, AnyError>> + Send + 'a>>;

/// A [`DocumentSource`] of any type, so one relay holds those of several kinds.
pub(super) trait AnySource: Send + Sync {
    fn load_any<'a>(&'a self, id: &'a str) -> Answer<'a, Option<SearchDocument>>;

    fn page_any<'a>(
        &'a self,
        tenant: &'a TenantId,
        after: Option<&'a str>,
        limit: usize,
    ) -> Answer<'a, Vec<String>>;
}

impl<S: DocumentSource> AnySource for S {
    fn load_any<'a>(&'a self, id: &'a str) -> Answer<'a, Option<SearchDocument>> {
        Box::pin(self.load(id))
    }

    fn page_any<'a>(
        &'a self,
        tenant: &'a TenantId,
        after: Option<&'a str>,
        limit: usize,
    ) -> Answer<'a, Vec<String>> {
        Box::pin(self.page(tenant, after, limit))
    }
}
