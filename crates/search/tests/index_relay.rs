//! The path from a committed change to the index, on the in-memory database and the fake index.

use chrono::{DateTime, TimeDelta, TimeZone as _, Utc};
use fundamental_core::AnyError;
use fundamental_core::model::{HasLeadingKey, SqlDb};
use fundamental_core::outbox::DrainReport;
use fundamental_db::{
    DatabaseError, Filter, IsolationLevel, KeyedRepository as _, OrderBy, OutboxClaim,
    OutboxClaimer, OutboxEnqueue as _, OutboxRow, QueryBuilder, QueryExecutor as _, Relay as _,
    Repository as _, RepositoryTransaction as _, RetryPolicy, drain_pending,
};
use fundamental_macros::Model;
use fundamental_search::{
    DocumentSource, IndexChange, IndexRelay, MemorySearchIndex, SearchDocument, SearchError,
    SearchGroup, SearchIndex as _, SearchKind, SearchWords, TenantId, TenantKeys as _,
};
use fundamental_sql::Repositories as _;
use fundamental_sql_memory::{MemoryDatabase, MemoryRepository};
use std::borrow::Cow;
use std::time::Duration;
use tracing_test::traced_test;
use uuid::Uuid;

const ARTICLE: &str = "article";

/// The app's own data.
#[derive(Clone, Debug, Model)]
#[model(sql)]
struct Article {
    #[model(id)]
    id: String,
    tenant: String,
    title: String,
}

/// The app's outbox row.
#[derive(Clone, Debug, Model)]
#[model(sql, outbox)]
struct Change {
    #[model(id)]
    id: Uuid,
    kind: String,
    document_id: String,
    tenant: String,
    relayed_at: Option<DateTime<Utc>>,
    #[model(unbound)]
    attempts: i64,
    #[model(unbound)]
    last_error: Option<String>,
    #[model(unbound)]
    next_attempt_at: DateTime<Utc>,
}

impl OutboxRow<SqlDb> for Change {
    type Scope = ();

    fn msg_id(&self) -> Cow<'_, str> {
        Cow::Owned(self.id.to_string())
    }

    fn attempts(&self) -> i64 {
        self.attempts
    }

    fn pending((): &()) -> QueryBuilder<Self, SqlDb, HasLeadingKey> {
        QueryBuilder::new()
            .filter(Filter::is_null(Self::RELAYED_AT))
            .already_addressed()
    }

    fn next_attempt_column() -> &'static str {
        Self::NEXT_ATTEMPT_AT
    }

    fn defer_until(&mut self, at: DateTime<Utc>) {
        self.next_attempt_at = at;
    }

    fn note_failure(&mut self, error: &str) {
        self.attempts += 1;
        self.last_error = Some(error.to_owned());
    }
}

impl IndexChange for Change {
    fn kind(&self) -> &str {
        &self.kind
    }

    fn document_id(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.document_id)
    }

    fn tenant(&self) -> TenantId {
        TenantId::new(self.tenant.as_str())
    }

    fn mark_relayed(&mut self, at: DateTime<Utc>) {
        self.relayed_at = Some(at);
    }
}

/// Claims the rows of the in-memory database, which has no claimer of its own.
struct Claims(MemoryDatabase);

impl OutboxClaimer<Change, SqlDb> for Claims {
    async fn claim(
        &self,
        scope: &(),
        batch: u64,
        now: DateTime<Utc>,
        lease_until: DateTime<Utc>,
    ) -> Result<OutboxClaim<Change>, AnyError> {
        let rows = self.0.repository::<Change>();
        let due = Change::pending(scope)
            .filter(Filter::lte(Change::NEXT_ATTEMPT_AT, now))
            .order_by(OrderBy::asc(Change::NEXT_ATTEMPT_AT))
            .limit(batch);
        let mut claim = OutboxClaim::empty();
        for mut row in rows.execute(&due).await? {
            row.defer_until(lease_until);
            claim.rows.push(rows.update(&row).await?);
        }
        Ok(claim)
    }

    async fn record_failure(
        &self,
        (): &(),
        row: &Change,
        leased_until: DateTime<Utc>,
    ) -> Result<bool, AnyError> {
        let rows = self.0.repository::<Change>();
        let held = rows.find_required(&row.id).await?;
        let own = held.relayed_at.is_none() && held.next_attempt_at == leased_until;
        if own {
            rows.update(row).await?;
        }
        Ok(own)
    }
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 28, 12, 0, 0)
        .single()
        .expect("a moment")
}

fn acme() -> TenantId {
    TenantId::new("acme")
}

fn article(id: &str, tenant: &str, title: &str) -> Article {
    Article {
        id: id.to_owned(),
        tenant: tenant.to_owned(),
        title: title.to_owned(),
    }
}

fn change(id: &str) -> Change {
    Change {
        id: Uuid::new_v4(),
        kind: ARTICLE.to_owned(),
        document_id: id.to_owned(),
        tenant: "acme".to_owned(),
        relayed_at: None,
        attempts: 0,
        last_error: None,
        next_attempt_at: now(),
    }
}

/// Reads the articles, and first checks that a search finds `finds` when it is given.
struct Articles {
    articles: MemoryRepository<Article>,
    finds: Option<(MemorySearchIndex, &'static [&'static str])>,
}

impl Articles {
    async fn check_search(&self) {
        if let Some((index, finds)) = &self.finds {
            let found = ids(index, "acme", "kept").await;
            assert_eq!(found, *finds, "a search during the rebuild");
        }
    }
}

impl DocumentSource for Articles {
    async fn load(&self, id: &str) -> Result<Option<SearchDocument>, AnyError> {
        self.check_search().await;
        let article = self.articles.find(&id.to_owned()).await?;
        Ok(article.map(|article| {
            SearchDocument::new(ARTICLE, article.id, TenantId::new(article.tenant), now())
                .with_field("title", article.title)
        }))
    }

    async fn page(
        &self,
        tenant: &TenantId,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<String>, AnyError> {
        self.check_search().await;
        let page = self
            .articles
            .query()
            .filter(Filter::eq(Article::TENANT, tenant.as_str()))
            .filter(Filter::gt(Article::ID, after.unwrap_or_default()))
            .order_by(OrderBy::asc(Article::ID))
            .limit(limit as u64);
        let page = self.articles.execute(&page).await?;
        Ok(page.into_iter().map(|article| article.id).collect())
    }
}

type ArticleRelay = IndexRelay<SqlDb, MemorySearchIndex, MemoryRepository<Change>>;

struct App {
    db: MemoryDatabase,
    index: MemorySearchIndex,
    relay: ArticleRelay,
}

impl App {
    async fn new() -> Self {
        let app = Self::undeclared();
        app.declare().await;
        app
    }

    /// An app whose index refuses every write, since its kind is not declared yet.
    fn undeclared() -> Self {
        let db = MemoryDatabase::new();
        let index = MemorySearchIndex::new(now());
        let source = Articles {
            articles: db.repository(),
            finds: None,
        };
        let relay =
            IndexRelay::new(index.clone(), db.repository::<Change>()).with_source(ARTICLE, source);
        Self { db, index, relay }
    }

    async fn declare(&self) {
        let kind = SearchKind::new(ARTICLE, ["title"]).expect("a kind");
        self.index.declare(&kind).await.expect("declared");
    }

    async fn save(&self, article: &Article) {
        let articles = self.db.repository::<Article>();
        articles.upsert(article).await.expect("saved");
    }

    async fn remove(&self, id: &str) {
        let articles = self.db.repository::<Article>();
        articles.delete(&id.to_owned()).await.expect("removed");
    }

    async fn enqueue(&self, change: &Change) {
        let changes = self.db.repository::<Change>();
        changes.insert(change).await.expect("enqueued");
    }

    async fn drain(&self, at: DateTime<Utc>) -> DrainReport {
        let claims = Claims(self.db.clone());
        drain_pending(&claims, &self.relay, &(), 10, RetryPolicy::default(), at)
            .await
            .expect("a claim")
    }

    async fn row(&self, change: &Change) -> Change {
        let changes = self.db.repository::<Change>();
        changes.find_required(&change.id).await.expect("the row")
    }

    /// Puts documents in the index that no outbox row or source told of.
    async fn index_directly(&self, documents: &[(&str, &str, &str)]) {
        let documents: Vec<SearchDocument> = documents
            .iter()
            .map(|(id, tenant, title)| {
                SearchDocument::new(ARTICLE, *id, TenantId::new(*tenant), now())
                    .with_field("title", *title)
            })
            .collect();
        self.index.upsert(&documents).await.expect("written");
    }
}

/// The ids of the tenant's articles that `words` finds.
async fn ids(index: &MemorySearchIndex, tenant: &str, words: &str) -> Vec<String> {
    let key = index
        .mint(&TenantId::new(tenant), Duration::from_secs(60))
        .expect("a key");
    let words = SearchWords::new(words).expect("words");
    let groups = [SearchGroup::new(ARTICLE, 1000)];
    let found = index.search(&key, &words, &groups).await.expect("found");
    found[0].iter().map(|hit| hit.document.id.clone()).collect()
}

#[tokio::test]
async fn a_row_sends_the_document_as_it_is_when_it_is_relayed() {
    let app = App::new().await;
    let row = change("1");
    app.save(&article("1", "acme", "velvet")).await;
    app.enqueue(&row).await;
    app.save(&article("1", "acme", "lantern")).await;

    assert_eq!(app.drain(now()).await.relayed, 1);
    assert_eq!(ids(&app.index, "acme", "lantern").await, ["1"]);
    assert!(ids(&app.index, "acme", "velvet").await.is_empty());
    assert!(app.row(&row).await.relayed_at.is_some());
    assert_eq!(app.drain(now()).await.claimed, 0, "a relayed row is done");
}

#[tokio::test]
async fn a_row_for_a_document_that_is_gone_deletes_it() {
    let app = App::new().await;
    app.index_directly(&[("1", "acme", "lantern"), ("2", "acme", "lantern")])
        .await;
    let row = change("1");
    app.enqueue(&row).await;

    assert_eq!(app.drain(now()).await.relayed, 1);
    assert_eq!(ids(&app.index, "acme", "").await, ["2"]);
    assert!(app.row(&row).await.relayed_at.is_some());
}

#[tokio::test]
async fn two_rows_relayed_twice_in_either_order_leave_the_same_index() {
    for order in [[0, 1, 0, 1], [1, 0, 1, 0], [1, 0, 0, 1]] {
        let changed = Some(article("1", "acme", "lantern"));
        assert_eq!(relay_two_rows(order, changed).await, ["1"], "{order:?}");
        assert!(relay_two_rows(order, None).await.is_empty(), "{order:?}");
    }
}

/// Relays two rows of the article `1`, which is `now_is` by then, in `order`; answers the ids the
/// index holds with its new title, after it checked that none has the old.
async fn relay_two_rows(order: [usize; 4], now_is: Option<Article>) -> Vec<String> {
    let app = App::new().await;
    app.index_directly(&[("1", "acme", "velvet")]).await;
    let rows = [change("1"), change("1")];
    for row in &rows {
        app.enqueue(row).await;
    }
    if let Some(article) = now_is {
        app.save(&article).await;
    }
    for at in order {
        app.relay.relay(&rows[at]).await.expect("relayed");
    }
    assert!(ids(&app.index, "acme", "velvet").await.is_empty());
    ids(&app.index, "acme", "lantern").await
}

#[tokio::test]
async fn a_row_of_a_transaction_that_rolls_back_is_never_relayed() {
    let app = App::new().await;
    let gave_up = || DatabaseError::transaction("the app gave up", false);
    let write = async |fails: bool, id: &str| {
        let (article, row) = (article(id, "acme", "lantern"), change(id));
        app.db
            .transaction(IsolationLevel::Serializable, async |tx| {
                tx.insert(&article).await?;
                tx.enqueue(&row).await?;
                fails.then(gave_up).map_or(Ok(()), Err)
            })
            .await
    };
    write(true, "1").await.expect_err("rolled back");
    write(false, "2").await.expect("committed");

    let report = app.drain(now()).await;
    assert_eq!((report.claimed, report.relayed), (1, 1));
    assert_eq!(ids(&app.index, "acme", "").await, ["2"]);
}

#[tokio::test]
async fn a_row_the_index_refuses_stays_pending_and_is_tried_again() {
    let app = App::undeclared();
    let row = change("1");
    app.save(&article("1", "acme", "lantern")).await;
    app.enqueue(&row).await;

    let report = app.drain(now()).await;
    assert_eq!((report.claimed, report.relayed), (1, 0));
    let failed = app.row(&row).await;
    assert_eq!(failed.relayed_at, None);
    assert_eq!(failed.attempts, 1);
    let recorded = failed.last_error.expect("the error is recorded");
    assert!(recorded.starts_with("[SEARCH_002] "), "{recorded}");
    let base = TimeDelta::from_std(RetryPolicy::default().base()).expect("a delay");
    assert!(
        failed.next_attempt_at > now() && failed.next_attempt_at <= now() + base,
        "the policy's first delay: {}",
        failed.next_attempt_at
    );

    app.declare().await;
    assert_eq!(app.drain(now()).await.claimed, 0, "it is not due yet");
    assert_eq!(app.drain(failed.next_attempt_at).await.relayed, 1);
    assert_eq!(ids(&app.index, "acme", "lantern").await, ["1"]);
    assert!(app.row(&row).await.relayed_at.is_some());
}

#[tokio::test]
async fn a_row_of_a_kind_without_a_source_fails_and_names_the_kind() {
    let app = App::new().await;
    let row = Change {
        kind: "recipe".to_owned(),
        ..change("1")
    };
    app.enqueue(&row).await;

    let refused = app.relay.relay(&row).await.expect_err("no source");
    assert!(
        matches!(
            refused.downcast_ref(),
            Some(SearchError::UnknownSource { kind }) if kind == "recipe"
        ),
        "{refused:?}"
    );
    assert_eq!(refused.get().error_code(), "SEARCH_016");
    assert_eq!(app.row(&row).await.relayed_at, None);
}

#[tokio::test]
#[traced_test]
async fn a_document_of_another_tenant_than_the_rows_is_refused_and_logged() {
    let app = App::new().await;
    let row = change("1");
    app.save(&article("1", "globex", "lantern")).await;
    app.enqueue(&row).await;

    assert_eq!(app.drain(now()).await.relayed, 0);
    for tenant in ["acme", "globex"] {
        assert!(ids(&app.index, tenant, "").await.is_empty(), "{tenant}");
    }
    let recorded = app.row(&row).await.last_error.expect("recorded");
    assert!(recorded.starts_with("[SEARCH_017] "), "{recorded}");
    assert!(logs_contain("SEARCH_017"));
}

#[tokio::test]
async fn a_rebuild_leaves_the_tenants_index_equal_to_its_source() {
    let app = App::new().await;
    // More than one page and one batch of each.
    for at in 0..250 {
        app.save(&article(&format!("a{at:03}"), "acme", "lantern"))
            .await;
    }
    app.save(&article("g1", "globex", "changed")).await;
    let stale: Vec<String> = (0..150).map(|at| format!("old{at:03}")).collect();
    let stale: Vec<(&str, &str, &str)> = stale
        .iter()
        .map(|id| (id.as_str(), "acme", "velvet"))
        .collect();
    app.index_directly(&stale).await;
    app.index_directly(&[
        ("a001", "acme", "velvet"),
        ("g1", "globex", "velvet"),
        ("g2", "globex", "velvet"),
    ])
    .await;

    app.relay.reindex(&acme()).await.expect("rebuilt");

    let mut found = ids(&app.index, "acme", "lantern").await;
    found.sort();
    let expected: Vec<String> = (0..250).map(|at| format!("a{at:03}")).collect();
    assert_eq!(found, expected);
    assert_eq!(ids(&app.index, "acme", "").await.len(), 250);
    assert_eq!(
        ids(&app.index, "globex", "velvet").await,
        ["g1", "g2"],
        "another tenant's documents are as they were"
    );
}

#[tokio::test]
async fn a_search_during_a_rebuild_finds_the_documents_that_did_not_change() {
    let app = App::new().await;
    app.index_directly(&[
        ("1", "acme", "kept"),
        ("2", "acme", "kept"),
        ("3", "acme", "velvet"),
        ("4", "acme", "velvet"),
    ])
    .await;
    for (id, title) in [("1", "kept"), ("2", "kept"), ("3", "lantern")] {
        app.save(&article(id, "acme", title)).await;
    }
    let source = Articles {
        articles: app.db.repository(),
        finds: Some((app.index.clone(), &["1", "2"])),
    };
    let relay = IndexRelay::new(app.index.clone(), app.db.repository::<Change>())
        .with_source(ARTICLE, source);

    relay.reindex(&acme()).await.expect("rebuilt");
    assert_eq!(ids(&app.index, "acme", "").await, ["1", "2", "3"]);
}

/// Lists the article it holds under every tenant, page after page.
struct Stuck(Article);

impl DocumentSource for Stuck {
    async fn load(&self, id: &str) -> Result<Option<SearchDocument>, AnyError> {
        let tenant = TenantId::new(self.0.tenant.as_str());
        Ok(Some(SearchDocument::new(ARTICLE, id, tenant, now())))
    }

    async fn page(
        &self,
        _tenant: &TenantId,
        _after: Option<&str>,
        _limit: usize,
    ) -> Result<Vec<String>, AnyError> {
        Ok(vec![self.0.id.clone()])
    }
}

#[tokio::test]
#[traced_test]
async fn a_rebuild_refuses_a_document_of_another_tenant_and_ends_when_a_page_comes_again() {
    let app = App::new().await;
    let relay = IndexRelay::new(app.index.clone(), app.db.repository::<Change>())
        .with_source(ARTICLE, Stuck(article("1", "acme", "lantern")));

    let refused = relay.reindex(&TenantId::new("globex")).await;
    let refused = refused.expect_err("foreign");
    assert!(
        matches!(
            refused.downcast_ref(),
            Some(SearchError::ForeignDocument { kind, id }) if kind == ARTICLE && id == "1"
        ),
        "{refused:?}"
    );
    assert!(logs_contain("ForeignDocument"));
    assert!(ids(&app.index, "acme", "").await.is_empty());

    relay.reindex(&acme()).await.expect("rebuilt");
    assert_eq!(ids(&app.index, "acme", "").await, ["1"]);
    assert!(logs_contain("the source gave a page again"));
}

#[tokio::test]
#[traced_test]
async fn the_logs_name_the_kind_and_the_id_and_no_text_of_a_document() {
    let app = App::new().await;
    app.save(&article("doc-1", "acme", "lantern")).await;
    app.enqueue(&change("doc-1")).await;
    app.drain(now()).await;
    app.remove("doc-1").await;
    app.relay.reindex(&acme()).await.expect("rebuilt");

    assert!(ids(&app.index, "acme", "").await.is_empty());
    assert!(logs_contain("documents sent"));
    assert!(logs_contain("doc-1"));
    assert!(logs_contain("kind indexed again"));
    assert!(!logs_contain("lantern"));
}
