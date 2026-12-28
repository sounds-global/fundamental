use super::document_source::AnySource;
use crate::{DocumentSource, IndexChange, SearchError, SearchIndex, TenantId};
use chrono::Utc;
use fundamental_core::AnyError;
use fundamental_core::model::{BoundTo, Database};
use fundamental_db::{Relay, Repository};
use std::collections::{BTreeMap, HashSet};
use std::marker::PhantomData;
use tracing::{debug, info, instrument, warn};

/// The most documents one write of a rebuild sends.
const BATCH: usize = 100;

/// Brings an index up to date from the outbox: the [`Relay`] of the app's [`IndexChange`] rows.
///
/// For each row it reads the document from the [`DocumentSource`] of the row's kind, writes it to
/// the index as it is now or deletes it when it is gone, and marks the row relayed. A row relayed
/// again, or after a later one, sends the same.
///
/// Two processes that send one document at the same moment can write what they read in the other
/// order; the document's next change, or a [`reindex`](Self::reindex), puts that right.
///
/// `D` is the database of the rows and `Rows` their repository.
pub struct IndexRelay<D, S, Rows> {
    index: S,
    rows: Rows,
    sources: BTreeMap<String, Box<dyn AnySource>>,
    _database: PhantomData<fn() -> D>,
}

impl<D: Database, S: SearchIndex, Rows> IndexRelay<D, S, Rows> {
    /// A relay to `index` that marks its rows in `rows`; it has no source yet.
    #[must_use]
    pub fn new<R>(index: S, rows: Rows) -> Self
    where
        R: BoundTo<D> + Send + Sync,
        Rows: Repository<R, D>,
    {
        Self {
            index,
            rows,
            sources: BTreeMap::new(),
            _database: PhantomData,
        }
    }

    /// Reads the documents of `kind` from `source`. The index must have the kind declared.
    #[must_use]
    pub fn with_source(mut self, kind: impl Into<String>, source: impl DocumentSource) -> Self {
        self.sources.insert(kind.into(), Box::new(source));
        self
    }

    /// Writes every document of `tenant` again, of every kind with a source, then deletes from
    /// the index those of the tenant that are gone. A search meanwhile finds the documents that
    /// did not change.
    ///
    /// # Errors
    ///
    /// [`SearchError::ForeignDocument`] when a source lists a document of another tenant, a
    /// source's own error or the index's. What was written stays, and the rebuild can run again.
    #[instrument(
        name = "fundamental.search.index_relay.reindex",
        skip(self),
        err(Debug)
    )]
    pub async fn reindex(&self, tenant: &TenantId) -> Result<(), AnyError> {
        for (kind, source) in &self.sources {
            let listed = self.send_listed(kind, source.as_ref(), tenant).await?;
            let mut unlisted = self.index.ids(kind, tenant).await?;
            unlisted.retain(|id| !listed.contains(id));
            // Asked for again, since one may have been made after its page was read.
            for ids in unlisted.chunks(BATCH) {
                self.send(kind, source.as_ref(), ids, None).await?;
            }
            info!(
                kind,
                listed = listed.len(),
                unlisted = unlisted.len(),
                "kind indexed again"
            );
        }
        Ok(())
    }

    /// Sends every document the source lists for `tenant`; answers their ids.
    async fn send_listed(
        &self,
        kind: &str,
        source: &dyn AnySource,
        tenant: &TenantId,
    ) -> Result<HashSet<String>, AnyError> {
        let mut listed = HashSet::new();
        let mut after: Option<String> = None;
        loop {
            let ids = source.page_any(tenant, after.as_deref(), BATCH).await?;
            self.send(kind, source, &ids, Some(tenant)).await?;
            after = ids.last().cloned();
            let before = listed.len();
            listed.extend(ids);
            if after.is_none() {
                return Ok(listed);
            }
            if listed.len() == before {
                warn!(
                    kind,
                    "the source gave a page again; it was taken for the last"
                );
                return Ok(listed);
            }
        }
    }

    /// Writes the documents `ids` of `kind` as they are now, and deletes those that are gone.
    /// Sends nothing when one is not of the tenant `expected`.
    async fn send(
        &self,
        kind: &str,
        source: &dyn AnySource,
        ids: &[String],
        expected: Option<&TenantId>,
    ) -> Result<(), AnyError> {
        let mut documents = Vec::new();
        let mut gone = Vec::new();
        for id in ids {
            match source.load_any(id).await? {
                Some(document) if expected.is_some_and(|tenant| document.tenant != *tenant) => {
                    return Err(AnyError::new(SearchError::ForeignDocument {
                        kind: kind.to_owned(),
                        id: id.clone(),
                    }));
                }
                Some(document) => documents.push(document),
                None => gone.push(id.as_str()),
            }
        }
        if !documents.is_empty() {
            self.index.upsert(&documents).await?;
        }
        if !gone.is_empty() {
            self.index.delete(kind, &gone).await?;
        }
        debug!(
            kind,
            written = documents.len(),
            deleted = gone.len(),
            "documents sent"
        );
        Ok(())
    }
}

impl<D, R, S, Rows> Relay<R> for IndexRelay<D, S, Rows>
where
    D: Database,
    R: IndexChange + BoundTo<D> + Clone + Send + Sync,
    S: SearchIndex,
    Rows: Repository<R, D>,
{
    #[instrument(name = "fundamental.search.index_relay.relay", skip_all, fields(kind = row.kind(), id = %row.document_id()))]
    async fn relay(&self, row: &R) -> Result<(), AnyError> {
        let kind = row.kind();
        let source = self
            .sources
            .get(kind)
            .ok_or_else(|| SearchError::UnknownSource {
                kind: kind.to_owned(),
            })?;
        let id = row.document_id().into_owned();
        self.send(kind, source.as_ref(), &[id], Some(&row.tenant()))
            .await?;
        let mut relayed = row.clone();
        relayed.mark_relayed(Utc::now());
        self.rows.update(&relayed).await?;
        Ok(())
    }
}
