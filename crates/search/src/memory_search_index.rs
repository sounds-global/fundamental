//! A search index held in memory, for tests.

use crate::search_words::words_in;
use crate::tenant_keys::later;
use crate::{
    FilterValue, SearchDocument, SearchError, SearchFilter, SearchGroup, SearchHit, SearchIndex,
    SearchKind, SearchWords, TenantId, TenantKey, TenantKeys, WordMatch,
};
use chrono::{DateTime, Utc};
use fundamental_core::secrets::SecretString;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tracing::{debug, instrument};

/// A [`SearchIndex`] and its [`TenantKeys`] in memory; clones share one index. Its time stands
/// still until [`advance`](Self::advance) moves it.
#[derive(Clone)]
pub struct MemorySearchIndex(Arc<Mutex<State>>);

struct State {
    now: DateTime<Utc>,
    kinds: HashMap<String, SearchKind>,
    /// By kind and id.
    documents: HashMap<(String, String), SearchDocument>,
    /// The tenant and the end of each key, by its value.
    keys: HashMap<String, (TenantId, DateTime<Utc>)>,
}

impl MemorySearchIndex {
    /// An empty index whose time is `now`.
    #[must_use]
    pub fn new(now: DateTime<Utc>) -> Self {
        Self(Arc::new(Mutex::new(State {
            now,
            kinds: HashMap::new(),
            documents: HashMap::new(),
            keys: HashMap::new(),
        })))
    }

    /// Moves its time forward by `by`.
    pub fn advance(&self, by: Duration) {
        let mut state = self.state();
        state.now = later(state.now, by);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl TenantKeys for MemorySearchIndex {
    #[instrument(name = "fundamental.search.memory.mint", skip(self))]
    fn mint(&self, tenant: &TenantId, lifetime: Duration) -> Result<TenantKey, SearchError> {
        Ok(self.state().mint(tenant, lifetime))
    }
}

impl SearchIndex for MemorySearchIndex {
    #[instrument(name = "fundamental.search.memory.declare", skip_all, fields(kind = kind.name()))]
    async fn declare(&self, kind: &SearchKind) -> Result<(), SearchError> {
        self.state()
            .kinds
            .insert(kind.name().to_owned(), kind.clone());
        debug!("search kind declared");
        Ok(())
    }

    #[instrument(name = "fundamental.search.memory.upsert", skip_all, fields(count = documents.len()))]
    async fn upsert(&self, documents: &[SearchDocument]) -> Result<(), SearchError> {
        let mut state = self.state();
        for document in documents {
            state.kind(&document.kind)?.check_document(document)?;
        }
        state.documents.extend(documents.iter().map(|document| {
            let place = (document.kind.clone(), document.id.clone());
            (place, document.clone())
        }));
        debug!("documents written");
        Ok(())
    }

    #[instrument(name = "fundamental.search.memory.delete", skip(self, ids), fields(count = ids.len()))]
    async fn delete(&self, kind: &str, ids: &[&str]) -> Result<(), SearchError> {
        let mut state = self.state();
        state.kind(kind)?;
        for id in ids {
            let held = state
                .documents
                .remove(&(kind.to_owned(), (*id).to_owned()))
                .is_some();
            debug!(id, held, "document deleted");
        }
        Ok(())
    }

    #[instrument(name = "fundamental.search.memory.ids", skip(self))]
    async fn ids(&self, kind: &str, tenant: &TenantId) -> Result<Vec<String>, SearchError> {
        let state = self.state();
        state.kind(kind)?;
        let held = state.documents.values();
        Ok(held
            .filter(|document| document.kind == kind && document.tenant == *tenant)
            .map(|document| document.id.clone())
            .collect())
    }

    #[instrument(name = "fundamental.search.memory.search", skip_all, fields(groups = groups.len()))]
    async fn search(
        &self,
        key: &TenantKey,
        words: &SearchWords,
        groups: &[SearchGroup],
    ) -> Result<Vec<Vec<SearchHit>>, SearchError> {
        let state = self.state();
        let tenant = state.tenant_of(key)?;
        let terms: Vec<String> = words.iter().map(str::to_lowercase).collect();
        groups
            .iter()
            .map(|group| state.search_group(tenant, &terms, group))
            .collect()
    }
}

impl State {
    fn mint(&mut self, tenant: &TenantId, lifetime: Duration) -> TenantKey {
        let value = format!("memory-tenant-key-{}", self.keys.len() + 1);
        let expires_at = later(self.now, lifetime);
        self.keys
            .insert(value.clone(), (tenant.clone(), expires_at));
        debug!(%expires_at, "tenant key minted");
        TenantKey::new(SecretString::new(value))
    }

    fn kind(&self, name: &str) -> Result<&SearchKind, SearchError> {
        self.kinds
            .get(name)
            .ok_or_else(|| SearchError::UnknownKind {
                kind: name.to_owned(),
            })
    }

    fn tenant_of(&self, key: &TenantKey) -> Result<&TenantId, SearchError> {
        let (tenant, expires_at) = self
            .keys
            .get(key.value().expose())
            .ok_or(SearchError::KeyRefused)?;
        if self.now >= *expires_at {
            return Err(SearchError::KeyExpired);
        }
        Ok(tenant)
    }

    fn search_group(
        &self,
        tenant: &TenantId,
        terms: &[String],
        group: &SearchGroup,
    ) -> Result<Vec<SearchHit>, SearchError> {
        let kind = self.kind(&group.kind)?;
        kind.check_group(group)?;
        let fields: Vec<&String> = kind
            .search_fields()
            .iter()
            .filter(|field| group.fields.is_empty() || group.fields.contains(field))
            .collect();
        let mut found: Vec<(usize, SearchHit)> = self
            .documents
            .values()
            .filter(|document| document.kind == group.kind && document.tenant == *tenant)
            .filter(|document| group.filters.iter().all(|filter| meets(document, filter)))
            .filter_map(|document| match_terms(document, &fields, terms))
            .collect();
        found.sort_by(|(rank, hit), (other_rank, other)| {
            let newest = Reverse(hit.document.updated_at);
            (rank, newest, &hit.document.id).cmp(&(
                other_rank,
                Reverse(other.document.updated_at),
                &other.document.id,
            ))
        });
        debug!(kind = %group.kind, found = found.len(), limit = group.limit, "group searched");
        Ok(found
            .into_iter()
            .take(group.limit)
            .map(|(_, hit)| hit)
            .collect())
    }
}

/// The document as a hit when every term matches, with a rank that is lower the earlier the
/// fields are in which they do.
fn match_terms(
    document: &SearchDocument,
    fields: &[&String],
    terms: &[String],
) -> Option<(usize, SearchHit)> {
    let mut first_fields: Vec<Option<usize>> = vec![None; terms.len()];
    let mut matches = Vec::new();
    for (position, field) in fields.iter().enumerate() {
        let text = document.fields.get(*field).map_or("", String::as_str);
        for (start, word) in words_in(text) {
            let folded = word.to_lowercase();
            let matched: Vec<usize> = (0..terms.len())
                .filter(|&at| {
                    let is_last = at + 1 == terms.len();
                    folded == terms[at] || (is_last && folded.starts_with(&terms[at]))
                })
                .collect();
            if matched.is_empty() {
                continue;
            }
            for at in matched {
                first_fields[at].get_or_insert(position);
            }
            matches.push(WordMatch {
                field: (*field).clone(),
                range: start..start + word.len(),
            });
        }
    }
    let rank = first_fields.into_iter().sum::<Option<usize>>()?;
    let document = document.clone();
    Some((rank, SearchHit { document, matches }))
}

fn meets(document: &SearchDocument, filter: &SearchFilter) -> bool {
    let Some(held) = document.filters.get(filter.field()) else {
        return false;
    };
    match filter {
        SearchFilter::Equals { value, .. } => held == value,
        SearchFilter::OneOf { values, .. } => values.contains(held),
        SearchFilter::AtOrAfter { moment, .. } => {
            matches!(held, FilterValue::Moment(at) if at >= moment)
        }
    }
}
