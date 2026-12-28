use crate::{
    SearchDocument, SearchError, SearchGroup, SearchHit, SearchKind, SearchWords, TenantId,
    TenantKey,
};
use std::future::Future;

/// Holds documents and finds them by their words: the port an app searches through.
///
/// The contract, which `Conformance` (feature `conformance`) checks:
///
/// - A [`TenantKey`] finds its own tenant's documents only, whatever the words and filters say.
/// - Every word must match, in any of the fields looked in; the last also matches as the start of
///   a word. Letter case is ignored. No words at all match every document.
/// - A match in an earlier search field of the kind ranks above one in a later field, and of two
///   equal matches the newer document comes first.
/// - Quotes, filter syntax and control characters in the words are never read as syntax.
/// - A write is done when its call returns, so the next search sees it.
/// - A kind or a field that was not declared is refused, in a write as in a search.
///
/// Finding words in spite of a spelling mistake is an engine's own extra.
pub trait SearchIndex: Send + Sync + 'static {
    /// Makes `kind` known, or changes it to this. Its documents stay.
    ///
    /// # Errors
    ///
    /// The engine's refusal.
    fn declare(&self, kind: &SearchKind) -> impl Future<Output = Result<(), SearchError>> + Send;

    /// Writes `documents`, each in place of the whole document of its kind and id, whichever
    /// tenant had it. Of two with one id the later stays.
    ///
    /// # Errors
    ///
    /// [`SearchError::UnknownKind`], [`SearchError::UnknownSearchField`] or
    /// [`SearchError::UnknownFilterField`], and nothing is written; or the engine's refusal.
    fn upsert(
        &self,
        documents: &[SearchDocument],
    ) -> impl Future<Output = Result<(), SearchError>> + Send;

    /// Deletes the documents of `kind` with these ids. An unknown id is already deleted.
    ///
    /// # Errors
    ///
    /// [`SearchError::UnknownKind`], or the engine's refusal.
    fn delete(
        &self,
        kind: &str,
        ids: &[&str],
    ) -> impl Future<Output = Result<(), SearchError>> + Send;

    /// The ids of every document of `kind` that `tenant` has in the index, in no order: what a
    /// rebuild compares with the app's data. It needs no key, so it is for the server only.
    ///
    /// # Errors
    ///
    /// [`SearchError::UnknownKind`], or the engine's refusal.
    fn ids(
        &self,
        kind: &str,
        tenant: &TenantId,
    ) -> impl Future<Output = Result<Vec<String>, SearchError>> + Send;

    /// Finds `words` among the documents of the key's tenant: one list per group, in the order of
    /// `groups`, best hit first.
    ///
    /// ```
    /// # use fundamental_search::{SearchError, SearchGroup, SearchIndex, SearchWords, TenantKey};
    /// async fn find(index: &impl SearchIndex, key: &TenantKey) -> Result<(), SearchError> {
    ///     let words = SearchWords::new("lantern")?;
    ///     index.search(key, &words, &[SearchGroup::new("article", 10)]).await?;
    ///     Ok(())
    /// }
    /// ```
    ///
    /// The same without a key does not compile:
    ///
    /// ```compile_fail,E0061
    /// # use fundamental_search::{SearchError, SearchGroup, SearchIndex, SearchWords, TenantKey};
    /// async fn find(index: &impl SearchIndex) -> Result<(), SearchError> {
    ///     let words = SearchWords::new("lantern")?;
    ///     index.search(&words, &[SearchGroup::new("article", 10)]).await?;
    ///     Ok(())
    /// }
    /// ```
    ///
    /// # Errors
    ///
    /// [`SearchError::KeyExpired`], [`SearchError::KeyRefused`], [`SearchError::UnknownKind`],
    /// [`SearchError::UnknownSearchField`], [`SearchError::UnknownFilterField`], or the engine's
    /// refusal.
    fn search(
        &self,
        key: &TenantKey,
        words: &SearchWords,
        groups: &[SearchGroup],
    ) -> impl Future<Output = Result<Vec<Vec<SearchHit>>, SearchError>> + Send;
}
