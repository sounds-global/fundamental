use super::engine::{Engine, EngineProblem};
use super::index_settings::IndexSettings;
use super::meilisearch_clock::{MeilisearchClock, SystemClock};
use super::record::{
    KEY, encode_id, filter_expression, from_document, read_id, tenant_filter, to_document,
};
use super::tenant_token::{is_over, sign};
use crate::search_words::words_in;
use crate::tenant_keys::later;
use crate::{
    MeilisearchSettings, SearchDocument, SearchError, SearchGroup, SearchHit, SearchIndex,
    SearchKind, SearchWords, TenantId, TenantKey, TenantKeys, WordMatch,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;
use tracing::{debug, info, instrument};

/// How long one request may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the engine may take to do a write.
const TASK_TIMEOUT: Duration = Duration::from_secs(60);
const FIRST_PAUSE: Duration = Duration::from_millis(20);
const LONGEST_PAUSE: Duration = Duration::from_secs(1);
const IDS_PER_PAGE: usize = 1000;
/// The words of a query the engine reads; it ignores the rest.
const ENGINE_WORDS: usize = 10;

/// A [`SearchIndex`] and its [`TenantKeys`] on a Meilisearch engine; clones share what was
/// declared.
///
/// Each kind is one index of the engine, with the kind's name. A process declares its kinds when
/// it starts: it can write, search and mint keys only for the kinds it declared, and a tenant key
/// finds only the kinds declared before it was minted.
///
/// Moments are kept to the microsecond, and a document's id is at most 383 bytes long. The engine
/// ranks the first ten words of a search; a hit that lacks one of the others is left out, so a
/// longer search can answer fewer hits than there are.
///
/// ```rust,no_run
/// # async fn start(config: &fundamental_config::FundamentalConfig) -> Result<(), Box<dyn std::error::Error>> {
/// use fundamental_search::{MeilisearchIndex, MeilisearchSettings, SearchIndex, SearchKind};
///
/// let index = MeilisearchIndex::new(MeilisearchSettings::from_config(config)?)?;
/// index.declare(&SearchKind::new("article", ["title", "body"])?).await?;
/// # Ok(())
/// # }
/// ```
pub struct MeilisearchIndex<C = SystemClock>(Arc<Inner<C>>);

struct Inner<C> {
    engine: Engine,
    settings: MeilisearchSettings,
    kinds: RwLock<BTreeMap<String, SearchKind>>,
    clock: C,
}

/// The engine's answer to a write, which it does later.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accepted {
    task_uid: u64,
}

#[derive(Deserialize)]
struct Task {
    status: TaskStatus,
    error: Option<EngineProblem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum TaskStatus {
    Enqueued,
    Processing,
    Succeeded,
    Failed,
    Canceled,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Query<'a> {
    index_uid: &'a str,
    q: &'a str,
    limit: usize,
    filter: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attributes_to_search_on: Option<&'a [String]>,
    matching_strategy: &'static str,
    show_matches_position: bool,
}

#[derive(Deserialize)]
struct Answer {
    results: Vec<GroupAnswer>,
}

#[derive(Deserialize)]
struct GroupAnswer {
    hits: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    #[serde(rename = "_matchesPosition", default)]
    matches: BTreeMap<String, Vec<Bounds>>,
    #[serde(flatten)]
    record: Map<String, Value>,
}

#[derive(Deserialize)]
struct Page {
    results: Vec<HeldKey>,
}

#[derive(Deserialize)]
struct HeldKey {
    #[serde(rename = "_key")]
    key: String,
}

/// In bytes.
#[derive(Deserialize)]
struct Bounds {
    start: usize,
    length: usize,
}

impl<C> Clone for MeilisearchIndex<C> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl MeilisearchIndex {
    /// The index on the engine of `settings`; nothing is sent yet.
    ///
    /// # Errors
    ///
    /// [`SearchError::InvalidSettings`] for an address that is not a URL, carries credentials, or
    /// is not `https` while its host is no loopback address.
    pub fn new(settings: MeilisearchSettings) -> Result<Self, SearchError> {
        Self::with_clock(settings, SystemClock, REQUEST_TIMEOUT)
    }
}

impl<C: MeilisearchClock> MeilisearchIndex<C> {
    /// As [`new`](MeilisearchIndex::new), with a clock and the longest one request may take.
    ///
    /// # Errors
    ///
    /// As [`new`](MeilisearchIndex::new).
    pub fn with_clock(
        settings: MeilisearchSettings,
        clock: C,
        request_timeout: Duration,
    ) -> Result<Self, SearchError> {
        Ok(Self(Arc::new(Inner {
            engine: Engine::new(&settings, request_timeout)?,
            settings,
            kinds: RwLock::default(),
            clock,
        })))
    }
}

impl<C: MeilisearchClock> TenantKeys for MeilisearchIndex<C> {
    #[instrument(name = "fundamental.search.meilisearch.mint", skip(self))]
    fn mint(&self, tenant: &TenantId, lifetime: Duration) -> Result<TenantKey, SearchError> {
        self.0.mint(tenant, lifetime)
    }
}

impl<C: MeilisearchClock> SearchIndex for MeilisearchIndex<C> {
    #[instrument(name = "fundamental.search.meilisearch.declare", skip_all, fields(kind = kind.name()))]
    async fn declare(&self, kind: &SearchKind) -> Result<(), SearchError> {
        self.0.settle(kind).await?;
        self.0
            .kinds
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(kind.name().to_owned(), kind.clone());
        Ok(())
    }

    #[instrument(name = "fundamental.search.meilisearch.upsert", skip_all, fields(count = documents.len()))]
    async fn upsert(&self, documents: &[SearchDocument]) -> Result<(), SearchError> {
        let mut records: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
        for document in documents {
            self.0.kind(&document.kind)?.check_document(document)?;
            records
                .entry(&document.kind)
                .or_default()
                .push(from_document(document));
        }
        for (kind, records) in records {
            self.0
                .write(
                    Method::POST,
                    &format!("/indexes/{kind}/documents?primaryKey={KEY}"),
                    &records,
                )
                .await?;
            debug!(kind, count = records.len(), "documents written");
        }
        Ok(())
    }

    #[instrument(name = "fundamental.search.meilisearch.delete", skip(self, ids), fields(count = ids.len()))]
    async fn delete(&self, kind: &str, ids: &[&str]) -> Result<(), SearchError> {
        self.0.kind(kind)?;
        if ids.is_empty() {
            return Ok(());
        }
        let keys: Vec<String> = ids.iter().map(|id| encode_id(id)).collect();
        self.0
            .write(
                Method::POST,
                &format!("/indexes/{kind}/documents/delete-batch"),
                &keys,
            )
            .await?;
        debug!("documents deleted");
        Ok(())
    }

    #[instrument(name = "fundamental.search.meilisearch.ids", skip(self))]
    async fn ids(&self, kind: &str, tenant: &TenantId) -> Result<Vec<String>, SearchError> {
        self.0.kind(kind)?;
        let path = format!("/indexes/{kind}/documents/fetch");
        let filter = tenant_filter(tenant);
        let mut ids = Vec::new();
        loop {
            let page = json!({
                "filter": filter,
                "fields": [KEY],
                "offset": ids.len(),
                "limit": IDS_PER_PAGE,
            });
            let key = &self.0.settings.write_key;
            let page: Page = self
                .0
                .engine
                .send(Method::POST, &path, key, Some(&page))
                .await?;
            let count = page.results.len();
            for held in page.results {
                ids.push(read_id(&held.key)?);
            }
            if count < IDS_PER_PAGE {
                debug!(count = ids.len(), "ids listed");
                return Ok(ids);
            }
        }
    }

    #[instrument(name = "fundamental.search.meilisearch.search", skip_all, fields(groups = groups.len()))]
    async fn search(
        &self,
        key: &TenantKey,
        words: &SearchWords,
        groups: &[SearchGroup],
    ) -> Result<Vec<Vec<SearchHit>>, SearchError> {
        let kinds = groups
            .iter()
            .map(|group| {
                let kind = self.0.kind(&group.kind)?;
                kind.check_group(group).map(|()| kind)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let words: Vec<&str> = words.iter().collect();
        let q = words.join(" ");
        let queries: Vec<Query<'_>> = groups.iter().map(|group| query(&q, group)).collect();
        let answer: Answer = self
            .0
            .engine
            .send(
                Method::POST,
                "/multi-search",
                key.value(),
                Some(&json!({ "queries": queries })),
            )
            .await
            .map_err(|error| match error {
                SearchError::EngineKeyRefused { .. } if is_over(key, self.0.clock.now()) => {
                    SearchError::KeyExpired
                }
                SearchError::EngineKeyRefused { .. } => SearchError::KeyRefused,
                error => error,
            })?;
        if answer.results.len() != groups.len() {
            return Err(SearchError::UnreadableAnswer {
                problem: "not one result for each group".to_owned(),
            });
        }
        kinds
            .iter()
            .zip(groups)
            .zip(answer.results)
            .map(|((kind, group), result)| read_hits(kind, group, &words, result))
            .collect()
    }
}

impl<C: MeilisearchClock> Inner<C> {
    fn kind(&self, name: &str) -> Result<SearchKind, SearchError> {
        self.kinds
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned()
            .ok_or_else(|| SearchError::UnknownKind {
                kind: name.to_owned(),
            })
    }

    fn mint(&self, tenant: &TenantId, lifetime: Duration) -> Result<TenantKey, SearchError> {
        let kinds = self.kinds.read().unwrap_or_else(PoisonError::into_inner);
        let expires_at = later(self.clock.now(), lifetime);
        let key = sign(
            &self.settings.search_key,
            &self.settings.search_key_id,
            tenant,
            kinds.keys(),
            expires_at,
        )?;
        debug!(%expires_at, kinds = kinds.len(), "tenant key minted");
        Ok(key)
    }

    /// Makes the engine's index of `kind` as it should be, or leaves it when it is.
    async fn settle(&self, kind: &SearchKind) -> Result<(), SearchError> {
        let path = format!("/indexes/{}/settings", kind.name());
        let wanted = IndexSettings::of(kind);
        let changed = self.held_settings(kind, &path).await?.as_ref() != Some(&wanted);
        if changed {
            self.write(Method::PATCH, &path, &wanted).await?;
        }
        info!(changed, "the engine's index has its settings");
        Ok(())
    }

    /// The settings of the engine's index of `kind`, which it makes when there is none. Settings
    /// someone wrote in another form do not read as ours, and are none.
    async fn held_settings(
        &self,
        kind: &SearchKind,
        path: &str,
    ) -> Result<Option<IndexSettings>, SearchError> {
        let held = self.engine.get(path, &self.settings.write_key).await;
        match held {
            Ok(held) => Ok(IndexSettings::deserialize::<Value>(held).ok()),
            Err(SearchError::EngineRefused { code, .. }) if code == "index_not_found" => {
                self.create(kind).await.map(|()| None)
            }
            Err(error) => Err(error),
        }
    }

    async fn create(&self, kind: &SearchKind) -> Result<(), SearchError> {
        let index = json!({ "uid": kind.name(), "primaryKey": KEY });
        match self.write(Method::POST, "/indexes", &index).await {
            Err(SearchError::TaskFailed { code, .. }) if code == "index_already_exists" => {
                debug!("another process made the engine's index first");
                Ok(())
            }
            made => made,
        }
    }

    /// Sends a write and waits until the engine has done it.
    async fn write(
        &self,
        method: Method,
        path: &str,
        body: &impl Serialize,
    ) -> Result<(), SearchError> {
        let key = &self.settings.write_key;
        let Accepted { task_uid: task } = self.engine.send(method, path, key, Some(body)).await?;
        let (mut waited, mut pause) = (Duration::ZERO, FIRST_PAUSE);
        loop {
            let answer: Task = self.engine.get(&format!("/tasks/{task}"), key).await?;
            match answer.status {
                TaskStatus::Succeeded => {
                    debug!(task, ?waited, "the engine did the task");
                    return Ok(());
                }
                TaskStatus::Failed | TaskStatus::Canceled => {
                    let code = answer
                        .error
                        .map_or_else(|| "canceled".to_owned(), |error| error.code);
                    return Err(SearchError::TaskFailed { task, code });
                }
                TaskStatus::Enqueued | TaskStatus::Processing if waited >= TASK_TIMEOUT => {
                    return Err(SearchError::EngineTimeout);
                }
                TaskStatus::Enqueued | TaskStatus::Processing => {}
            }
            self.clock.sleep(pause).await;
            waited += pause;
            pause = (pause * 2).min(LONGEST_PAUSE);
        }
    }
}

fn query<'a>(q: &'a str, group: &'a SearchGroup) -> Query<'a> {
    Query {
        index_uid: &group.kind,
        q,
        limit: group.limit,
        filter: group.filters.iter().map(filter_expression).collect(),
        attributes_to_search_on: (!group.fields.is_empty()).then_some(&group.fields),
        matching_strategy: "all",
        show_matches_position: true,
    }
}

fn read_hits(
    kind: &SearchKind,
    group: &SearchGroup,
    words: &[&str],
    answer: GroupAnswer,
) -> Result<Vec<SearchHit>, SearchError> {
    let answered = answer.hits.len();
    let mut hits = Vec::with_capacity(answered);
    for hit in answer.hits {
        let document = to_document(kind, &hit.record)?;
        if has_the_later_words(&document, group, words) {
            let matches = matches_of(kind, group, &document, &hit)?;
            hits.push(SearchHit { document, matches });
        }
    }
    debug!(
        kind = kind.name(),
        found = hits.len(),
        left_out = answered - hits.len(),
        limit = group.limit,
        "group searched"
    );
    Ok(hits)
}

/// Whether the document has the words from the last the engine reads on, which it takes for the
/// last of all.
fn has_the_later_words(document: &SearchDocument, group: &SearchGroup, words: &[&str]) -> bool {
    if words.len() <= ENGINE_WORDS {
        return true;
    }
    let held: Vec<String> = document
        .fields
        .iter()
        .filter(|(field, _)| group.fields.is_empty() || group.fields.contains(field))
        .flat_map(|(_, text)| words_in(text))
        .map(|(_, word)| word.to_lowercase())
        .collect();
    (ENGINE_WORDS - 1..words.len()).all(|at| {
        let word = words[at].to_lowercase();
        let is_last = at + 1 == words.len();
        held.iter()
            .any(|held| *held == word || (is_last && held.starts_with(&word)))
    })
}

/// The matches in the fields the group looked in: the engine tells of the others too.
fn matches_of(
    kind: &SearchKind,
    group: &SearchGroup,
    document: &SearchDocument,
    hit: &Hit,
) -> Result<Vec<WordMatch>, SearchError> {
    let mut matches = Vec::new();
    let looked_in = |field: &&String| group.fields.is_empty() || group.fields.contains(field);
    for field in kind.search_fields().iter().filter(looked_in) {
        for bounds in hit.matches.get(field).into_iter().flatten() {
            let range = bounds.start..bounds.start.saturating_add(bounds.length);
            let text = document.fields.get(field);
            if text.and_then(|text| text.get(range.clone())).is_none() {
                return Err(SearchError::UnreadableAnswer {
                    problem: "a match lies outside its field".to_owned(),
                });
            }
            matches.push(WordMatch {
                field: field.clone(),
                range,
            });
        }
    }
    Ok(matches)
}
