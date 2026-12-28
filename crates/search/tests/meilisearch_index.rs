//! The Meilisearch adapter against answers recorded from Meilisearch v1.60.2.

mod support;

use chrono::{DateTime, TimeDelta, Utc};
use fundamental_core::Error as _;
use fundamental_core::secrets::SecretString;
use fundamental_search::{
    MeilisearchIndex, MeilisearchSettings, SearchDocument, SearchError, SearchFilter, SearchGroup,
    SearchHit, SearchIndex, SearchKind, SearchWords, TenantId, TenantKey, TenantKeys, WordMatch,
};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde_json::{Value, json};
use std::time::Duration;
use support::{Recorded, StillClock};
use tracing_test::traced_test;

const WRITE_KEY: &str = "write-key-value";
const SEARCH_KEY: &str = "search-key-value";
const SEARCH_KEY_ID: &str = "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d";
const MINUTE: Duration = Duration::from_secs(60);

fn settings(address: &str) -> MeilisearchSettings {
    MeilisearchSettings {
        address: address.to_owned(),
        write_key: SecretString::new(WRITE_KEY.to_owned()),
        search_key: SecretString::new(SEARCH_KEY.to_owned()),
        search_key_id: SEARCH_KEY_ID.to_owned(),
    }
}

fn index(engine: &Recorded) -> MeilisearchIndex<StillClock> {
    MeilisearchIndex::with_clock(settings(engine.address()), StillClock, MINUTE).expect("an index")
}

fn article() -> SearchKind {
    SearchKind::new("article", ["title", "body"])
        .and_then(|kind| kind.with_filter_fields(["status", "due"]))
        .expect("a kind")
}

fn moment() -> DateTime<Utc> {
    DateTime::UNIX_EPOCH + TimeDelta::microseconds(1_500_000)
}

fn lamp() -> SearchDocument {
    SearchDocument::new("article", "å/1", TenantId::new("acme"), moment())
        .with_field("title", "Über Lantern")
        .with_filter("status", "open")
        .with_filter("due", moment())
}

/// The document of [`lamp`] as the engine holds it.
fn lamp_record() -> Value {
    json!({
        "_key": "w6UvMQ",
        "_tenant": "acme",
        "_tenant_hash": blake3::hash(b"acme").to_hex().to_string(),
        "_updated_at": 1_500_000,
        "title": "Über Lantern",
        "status": "open",
        "due": 1_500_000,
    })
}

fn wanted_settings() -> Value {
    json!({
        "searchableAttributes": ["title", "body"],
        "filterableAttributes": ["_tenant_hash", "due", "status"],
        "sortableAttributes": ["_updated_at"],
        "rankingRules": ["words", "typo", "attributeRank", "_updated_at:desc"],
    })
}

/// What `GET /indexes/article/settings` answers once the kind is declared.
fn held_settings() -> Value {
    let mut held = wanted_settings();
    held["filterableAttributes"] = json!(["status", "due", "_tenant_hash"]);
    held["displayedAttributes"] = json!(["*"]);
    held["pagination"] = json!({ "maxTotalHits": 1000 });
    held
}

fn accepted(task: u64) -> Value {
    json!({
        "taskUid": task,
        "indexUid": "article",
        "status": "enqueued",
        "type": "documentAdditionOrUpdate",
        "enqueuedAt": "2026-12-28T19:36:47.537430249Z",
    })
}

fn task(status: &str, code: Option<&str>) -> Value {
    let error = code.map(|code| {
        json!({
            "message": "Document identifier `\"brass lantern\"` is invalid.",
            "code": code,
            "type": "invalid_request",
            "link": format!("https://docs.meilisearch.com/errors#{code}"),
        })
    });
    json!({ "uid": 3, "batchUid": 3, "indexUid": "article", "status": status, "error": error })
}

fn problem(code: &str) -> Value {
    json!({ "message": "brass lantern", "code": code, "type": "auth", "link": "" })
}

/// An index that has declared [`article`], on an engine that then gives `answers`.
async fn declared(answers: Vec<(u16, Value)>) -> (Recorded, MeilisearchIndex<StillClock>) {
    let engine = Recorded::start(vec![(200, held_settings())]).await;
    let index = index(&engine);
    index.declare(&article()).await.expect("declared");
    engine.requests();
    engine.answer(answers);
    (engine, index)
}

fn key(index: &MeilisearchIndex<StillClock>) -> TenantKey {
    index.mint(&TenantId::new("acme"), MINUTE).expect("a key")
}

async fn search(
    index: &MeilisearchIndex<StillClock>,
    text: &str,
) -> Result<Vec<Vec<SearchHit>>, SearchError> {
    let words = SearchWords::new(text).expect("words");
    let groups = [SearchGroup::new("article", 10)];
    index.search(&key(index), &words, &groups).await
}

#[tokio::test]
async fn declaring_a_new_kind_makes_its_index_and_sets_its_attributes() {
    let engine = Recorded::start(vec![
        (404, problem("index_not_found")),
        (202, accepted(1)),
        (200, task("succeeded", None)),
        (202, accepted(2)),
        (200, task("succeeded", None)),
    ])
    .await;
    index(&engine).declare(&article()).await.expect("declared");

    let requests = engine.requests();
    let sent: Vec<&str> = requests.iter().map(|sent| sent.line.as_str()).collect();
    assert_eq!(
        sent,
        [
            "GET /indexes/article/settings",
            "POST /indexes",
            "GET /tasks/1",
            "PATCH /indexes/article/settings",
            "GET /tasks/2",
        ]
    );
    assert_eq!(
        requests[1].body,
        json!({ "uid": "article", "primaryKey": "_key" })
    );
    assert_eq!(requests[3].body, wanted_settings());
    assert!(requests.iter().all(|sent| sent.key == WRITE_KEY));
}

#[tokio::test]
async fn an_index_another_process_made_first_is_used() {
    let engine = Recorded::start(vec![
        (404, problem("index_not_found")),
        (202, accepted(1)),
        (200, task("failed", Some("index_already_exists"))),
        (202, accepted(2)),
        (200, task("succeeded", None)),
    ])
    .await;
    index(&engine).declare(&article()).await.expect("declared");
    assert_eq!(engine.requests().len(), 5);
}

#[tokio::test]
async fn declaring_a_kind_twice_sends_no_second_settings_change() {
    let mut defaults = held_settings();
    defaults["searchableAttributes"] = json!(["*"]);
    let engine = Recorded::start(vec![
        (200, defaults),
        (202, accepted(1)),
        (200, task("succeeded", None)),
        (200, held_settings()),
    ])
    .await;
    let index = index(&engine);
    index.declare(&article()).await.expect("declared");
    index.declare(&article()).await.expect("declared again");

    let requests = engine.requests();
    let changes = requests
        .iter()
        .filter(|sent| sent.line.starts_with("PATCH"))
        .count();
    assert_eq!(changes, 1);
    assert_eq!(requests.len(), 4);
}

#[tokio::test]
async fn an_upsert_sends_the_whole_document_and_waits_for_the_task() {
    let (engine, index) = declared(vec![
        (202, accepted(3)),
        (200, task("enqueued", None)),
        (200, task("processing", None)),
        (200, task("succeeded", None)),
    ])
    .await;
    index.upsert(&[lamp()]).await.expect("written");

    let requests = engine.requests();
    assert_eq!(
        requests[0].line,
        "POST /indexes/article/documents?primaryKey=_key"
    );
    assert_eq!(requests[0].body, json!([lamp_record()]));
    assert_eq!(requests.len(), 4);
    assert!(
        requests[1..]
            .iter()
            .all(|sent| sent.line == "GET /tasks/3" && sent.key == WRITE_KEY)
    );
}

#[tokio::test]
async fn a_delete_sends_encoded_ids_and_waits_for_the_task() {
    let (engine, index) = declared(vec![(202, accepted(4)), (200, task("succeeded", None))]).await;
    index.delete("article", &["å/1", "2"]).await.expect("gone");

    let requests = engine.requests();
    assert_eq!(
        requests[0].line,
        "POST /indexes/article/documents/delete-batch"
    );
    assert_eq!(requests[0].body, json!(["w6UvMQ", "Mg"]));
    assert_eq!(requests[1].line, "GET /tasks/4");
}

#[tokio::test]
async fn the_ids_of_a_tenant_are_read_a_page_at_a_time() {
    let full = json!({ "results": vec![json!({ "_key": "w6UvMQ" }); 1000], "total": 1001 });
    let last = json!({ "results": [{ "_key": "Mg" }], "offset": 1000, "total": 1001 });
    let (engine, index) = declared(vec![(200, full), (200, last)]).await;
    let ids = index.ids("article", &TenantId::new("acme")).await;
    let ids = ids.expect("the ids");
    assert_eq!(ids.len(), 1001);
    assert_eq!([&ids[0], &ids[1000]], ["å/1", "2"]);

    let requests = engine.requests();
    assert_eq!(requests.len(), 2);
    for (sent, offset) in requests.iter().zip([0, 1000]) {
        assert_eq!(sent.line, "POST /indexes/article/documents/fetch");
        assert_eq!(sent.key, WRITE_KEY);
        let filter = format!("_tenant_hash = \"{}\"", blake3::hash(b"acme").to_hex());
        assert_eq!(
            sent.body,
            json!({ "filter": filter, "fields": ["_key"], "offset": offset, "limit": 1000 })
        );
    }
}

#[tokio::test]
async fn a_search_sends_every_group_in_one_request_and_reads_the_hits() {
    let mut hit = lamp_record();
    hit["body"] = "a lantern".into();
    hit["_matchesPosition"] = json!({
        "body": [{ "start": 2, "length": 4 }],
        "title": [{ "start": 6, "length": 4 }],
    });
    let answer = json!({ "results": [
        { "indexUid": "article", "hits": [hit], "query": "uber lant", "limit": 10 },
        { "indexUid": "article", "hits": [], "query": "uber lant", "limit": 2 },
    ] });
    let (engine, index) = declared(vec![(200, answer)]).await;
    let key = key(&index);
    let groups = [
        SearchGroup::new("article", 10)
            .in_fields(["title"])
            .with_filter(SearchFilter::equals("status", "a \"b\" \\"))
            .with_filter(SearchFilter::at_or_after("due", moment())),
        SearchGroup::new("article", 2).with_filter(SearchFilter::one_of("status", ["a", "b"])),
    ];
    let words = SearchWords::new("\"uber\" -lant").expect("words");
    let found = index.search(&key, &words, &groups).await.expect("found");

    let requests = engine.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].line, "POST /multi-search");
    assert_eq!(
        requests[0].body,
        json!({ "queries": [
            {
                "indexUid": "article",
                "q": "uber lant",
                "limit": 10,
                "filter": ["status = \"a \\\"b\\\" \\\\\"", "due >= 1500000"],
                "attributesToSearchOn": ["title"],
                "matchingStrategy": "all",
                "showMatchesPosition": true,
            },
            {
                "indexUid": "article",
                "q": "uber lant",
                "limit": 2,
                "filter": ["status IN [\"a\", \"b\"]"],
                "matchingStrategy": "all",
                "showMatchesPosition": true,
            },
        ] })
    );
    let matched = SearchHit {
        document: lamp().with_field("body", "a lantern"),
        matches: vec![WordMatch {
            field: "title".to_owned(),
            range: 6..10,
        }],
    };
    assert_eq!(found, [vec![matched], vec![]]);
}

#[tokio::test]
async fn a_search_is_signed_with_the_tenant_key_only() {
    let (engine, index) = declared(vec![(200, json!({ "results": [{ "hits": [] }] }))]).await;
    let key = key(&index);
    let groups = [SearchGroup::new("article", 10)];
    let words = SearchWords::new("lantern").expect("words");
    index.search(&key, &words, &groups).await.expect("found");

    let requests = engine.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].key, *key.value().expose());
    for secret in [WRITE_KEY, SEARCH_KEY] {
        assert!(!requests[0].raw.contains(secret), "{}", requests[0].raw);
    }
}

#[tokio::test]
async fn a_hit_that_lacks_a_word_after_the_tenth_is_left_out() {
    let ten = "a b c d e f g h i j";
    let record = |id: &str, title: String| {
        let mut record = lamp_record();
        record["_key"] = id.into();
        record["title"] = title.into();
        record
    };
    let answer = json!({ "results": [{ "hits": [
        record("MQ", format!("{ten} lantern")),
        record("Mg", format!("{ten} velvet")),
    ] }] });
    let (_engine, index) = declared(vec![(200, answer)]).await;
    let found = search(&index, &format!("{ten} LANT")).await.expect("found");
    let ids: Vec<&str> = found[0]
        .iter()
        .map(|hit| hit.document.id.as_str())
        .collect();
    assert_eq!(ids, ["1"]);
}

#[tokio::test]
async fn a_tenant_key_names_the_tenant_filter_of_each_index_and_its_end() {
    let engine = Recorded::start(vec![(200, held_settings()), (200, held_settings())]).await;
    let index = index(&engine);
    index.declare(&article()).await.expect("declared");
    let recipe = SearchKind::new("recipe", ["title", "body"])
        .and_then(|kind| kind.with_filter_fields(["status", "due"]))
        .expect("a kind");
    index.declare(&recipe).await.expect("declared");

    let key = index.mint(&TenantId::new("acme"), MINUTE).expect("a key");
    let token = key.value().expose();
    let header = decode_header(token).expect("a header");
    assert_eq!(header.alg, Algorithm::HS256);
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = false;
    let secret = DecodingKey::from_secret(SEARCH_KEY.as_bytes());
    let payload = decode::<Value>(token, &secret, &validation).expect("signed");
    let filter = format!("_tenant_hash = \"{}\"", blake3::hash(b"acme").to_hex());
    assert_eq!(
        payload.claims,
        json!({
            "apiKeyUid": SEARCH_KEY_ID,
            "exp": StillClock::NOW.timestamp() + 60,
            "searchRules": {
                "article": { "filter": filter },
                "recipe": { "filter": filter },
            },
        })
    );
}

#[tokio::test]
async fn a_refused_tenant_key_is_expired_when_its_end_has_passed() {
    let refusal = || (403, problem("invalid_api_key"));
    let (_engine, index) = declared(vec![refusal(), refusal()]).await;
    let refused = search(&index, "lantern").await;
    assert!(
        matches!(refused, Err(SearchError::KeyRefused)),
        "{refused:?}"
    );

    let over = index
        .mint(&TenantId::new("acme"), Duration::ZERO)
        .expect("a key");
    let words = SearchWords::new("").expect("words");
    let groups = [SearchGroup::new("article", 10)];
    let refused = index.search(&over, &words, &groups).await;
    assert!(
        matches!(refused, Err(SearchError::KeyExpired)),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_failed_task_is_an_error_with_the_engines_code() {
    let (_engine, index) = declared(vec![
        (202, accepted(3)),
        (200, task("failed", Some("invalid_document_id"))),
    ])
    .await;
    let failed = index.upsert(&[lamp()]).await.expect_err("failed");
    assert!(
        matches!(&failed, SearchError::TaskFailed { task: 3, code } if code == "invalid_document_id"),
        "{failed:?}"
    );
    assert_eq!(failed.error_code(), "SEARCH_008");
    assert!(!failed.is_retryable());
}

#[tokio::test]
async fn a_refused_write_key_is_an_error_that_is_not_the_tenants() {
    let (_engine, index) = declared(vec![(403, problem("invalid_api_key"))]).await;
    let refused = index.upsert(&[lamp()]).await.expect_err("refused");
    assert!(
        matches!(&refused, SearchError::EngineKeyRefused { code } if code == "invalid_api_key"),
        "{refused:?}"
    );
    assert_eq!(refused.error_code(), "SEARCH_009");
    assert!(!refused.is_retryable());
}

#[tokio::test]
async fn a_task_that_does_not_finish_is_a_retryable_timeout() {
    let mut answers = vec![(202, accepted(3))];
    answers.extend((0..80).map(|_| (200, task("processing", None))));
    let (_engine, index) = declared(answers).await;
    let late = index.upsert(&[lamp()]).await.expect_err("late");
    assert!(matches!(late, SearchError::EngineTimeout), "{late:?}");
    assert_eq!(late.error_code(), "SEARCH_010");
    assert!(late.is_retryable());
}

#[tokio::test]
async fn an_engine_that_does_not_answer_is_a_retryable_timeout() {
    // It accepts the connection and says nothing.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}", silent.local_addr().expect("an address"));
    let index =
        MeilisearchIndex::with_clock(settings(&address), StillClock, Duration::from_millis(20))
            .expect("an index");
    let late = index.declare(&article()).await.expect_err("late");
    assert!(matches!(late, SearchError::EngineTimeout), "{late:?}");
}

#[tokio::test]
async fn an_engine_that_cannot_be_reached_is_a_retryable_error() {
    let index = MeilisearchIndex::new(settings("http://127.0.0.1:1")).expect("an index");
    let refused = index.declare(&article()).await.expect_err("refused");
    assert!(
        matches!(refused, SearchError::EngineUnreachable { .. }),
        "{refused:?}"
    );
    assert!(refused.is_retryable());
}

#[tokio::test]
async fn an_answer_that_cannot_be_read_is_an_error() {
    let outside = {
        let mut hit = lamp_record();
        hit["_matchesPosition"] = json!({ "title": [{ "start": 1, "length": 4 }] });
        json!({ "results": [{ "hits": [hit] }] })
    };
    for answer in [
        json!({ "results": "brass lantern" }),
        json!({ "results": [] }),
        json!({ "results": [{ "hits": [{ "_key": "MQ" }] }] }),
        outside,
        json!("x".repeat(32 * 1024 * 1024)),
    ] {
        let (_engine, index) = declared(vec![(200, answer)]).await;
        let unread = search(&index, "lantern").await.expect_err("unreadable");
        assert!(
            matches!(unread, SearchError::UnreadableAnswer { .. }),
            "{unread:?}"
        );
        assert_eq!(unread.error_code(), "SEARCH_011");
        assert!(!unread.is_retryable());
        assert!(!format!("{unread:?}").contains("lantern"), "{unread:?}");
    }
}

#[tokio::test]
async fn a_server_error_is_retryable_and_another_refusal_is_not() {
    let (_engine, index) = declared(vec![
        (503, problem("too_many_search_requests")),
        (400, problem("invalid_search_filter")),
    ])
    .await;
    let failed = search(&index, "lantern").await.expect_err("failed");
    assert!(
        matches!(&failed, SearchError::EngineFailed { http: 503, code } if code == "too_many_search_requests"),
        "{failed:?}"
    );
    assert!(failed.is_retryable());

    let refused = search(&index, "lantern").await.expect_err("refused");
    assert!(
        matches!(&refused, SearchError::EngineRefused { http: 400, code } if code == "invalid_search_filter"),
        "{refused:?}"
    );
    assert!(!refused.is_retryable());
}

#[test]
fn an_address_without_tls_is_refused_unless_it_is_loopback() {
    for address in [
        "https://search.example.com",
        "http://127.0.0.1:7700",
        "http://localhost:7700/",
        "http://[::1]:7700",
    ] {
        assert!(
            MeilisearchIndex::new(settings(address)).is_ok(),
            "{address}"
        );
    }
    for address in [
        "http://search.example.com",
        "http://10.0.0.7:7700",
        "http://localhost.example.com",
        "http://localhost@example.com",
        "https://user:pass@search.example.com",
        "ftp://localhost",
        "localhost:7700",
        "",
    ] {
        let refused = MeilisearchIndex::new(settings(address)).err();
        assert!(
            matches!(refused, Some(SearchError::InvalidSettings { .. })),
            "{address}: {refused:?}"
        );
    }
}

#[tokio::test]
#[traced_test]
async fn no_log_error_or_span_holds_a_key_the_words_or_a_documents_text() {
    let (_engine, index) = declared(vec![
        (202, accepted(3)),
        (200, task("succeeded", None)),
        (202, accepted(3)),
        (200, task("failed", Some("invalid_document_id"))),
        (403, problem("invalid_api_key")),
        (200, json!({ "results": [{ "hits": [lamp_record()] }] })),
        (403, problem("invalid_api_key")),
    ])
    .await;
    let key = key(&index);
    index.upsert(&[lamp()]).await.expect("written");
    let failed = index.upsert(&[lamp()]).await.expect_err("failed");
    let refused = index.delete("article", &["1"]).await.expect_err("refused");
    search(&index, "lantern").await.expect("found");
    let forged = search(&index, "lantern").await.expect_err("refused");

    assert!(logs_contain("tenant key minted"));
    assert!(logs_contain("the engine did the task"));
    let printed = format!(
        "{failed:?} {failed} {refused:?} {refused} {forged:?} {forged} {:?} {key:?}",
        settings("https://search.example.com")
    );
    for secret in [
        WRITE_KEY,
        SEARCH_KEY,
        key.value().expose(),
        "lantern",
        "Lantern",
    ] {
        assert!(!logs_contain(secret), "{secret} was logged");
        assert!(!printed.contains(secret), "{secret} was printed: {printed}");
    }
}
