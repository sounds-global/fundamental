//! The fake keeps the port's contract, so an app's tests search without an engine.

use chrono::{DateTime, Utc};
use fundamental_core::Error as _;
use fundamental_core::secrets::SecretString;
use fundamental_search::{
    Conformance, MemorySearchIndex, SearchDocument, SearchError, SearchFilter, SearchGroup,
    SearchHit, SearchIndex, SearchKind, SearchWords, TenantId, TenantKey, TenantKeys,
};
use std::time::Duration;
use tracing_test::traced_test;

const NOW: DateTime<Utc> = DateTime::UNIX_EPOCH;
const MINUTE: Duration = Duration::from_secs(60);

/// An index with one article of each of the tenants `a` and `b`, its id the tenant's.
async fn index() -> MemorySearchIndex {
    let index = MemorySearchIndex::new(NOW);
    let article = SearchKind::new("article", ["title"])
        .and_then(|kind| kind.with_filter_fields(["tenant"]))
        .expect("a kind");
    index.declare(&article).await.expect("declared");
    let documents = ["a", "b"].map(|tenant| {
        SearchDocument::new("article", tenant, TenantId::new(tenant), NOW)
            .with_field("title", "Brass lantern")
            .with_filter("tenant", tenant)
    });
    index.upsert(&documents).await.expect("written");
    index
}

fn key(index: &MemorySearchIndex, tenant: &str) -> TenantKey {
    index.mint(&TenantId::new(tenant), MINUTE).expect("a key")
}

async fn search(
    index: &MemorySearchIndex,
    key: &TenantKey,
    group: SearchGroup,
) -> Result<Vec<Vec<SearchHit>>, SearchError> {
    let words = SearchWords::new("lantern").expect("words");
    index.search(key, &words, &[group]).await
}

#[tokio::test]
async fn the_memory_index_passes_the_conformance_suite() {
    let index = MemorySearchIndex::new(NOW);
    let expired = key(&index, "acme");
    index.advance(MINUTE);
    Conformance::check(&index, &expired).await;
}

#[tokio::test]
async fn a_key_finds_nothing_of_another_tenant_even_when_the_query_filters_on_it() {
    let index = index().await;
    let key = key(&index, "a");

    let own = search(&index, &key, SearchGroup::new("article", 10)).await;
    let own = own.expect("an answer");
    assert_eq!(own[0].len(), 1);
    assert_eq!(own[0][0].document.id, "a");

    let of_b = SearchGroup::new("article", 10).with_filter(SearchFilter::equals("tenant", "b"));
    let of_b = search(&index, &key, of_b).await.expect("an answer");
    assert_eq!(of_b, [vec![]]);
}

#[tokio::test]
async fn a_key_works_until_its_lifetime_is_over_and_is_then_refused_as_expired() {
    let index = index().await;
    let key = key(&index, "a");
    let group = || SearchGroup::new("article", 10);

    index.advance(MINUTE - Duration::from_nanos(1));
    assert!(search(&index, &key, group()).await.is_ok());

    index.advance(Duration::from_nanos(1));
    let refused = search(&index, &key, group()).await.expect_err("expired");
    assert!(matches!(refused, SearchError::KeyExpired), "{refused:?}");
    assert_eq!(refused.error_code(), "SEARCH_006");
    assert_eq!(refused.http_status_code(), 401);
}

#[tokio::test]
async fn a_lifetime_past_the_last_moment_is_a_key_that_works() {
    let index = index().await;
    let key = index.mint(&TenantId::new("a"), Duration::MAX).expect("key");
    let found = search(&index, &key, SearchGroup::new("article", 10)).await;
    assert_eq!(found.expect("an answer")[0].len(), 1);
}

#[tokio::test]
async fn a_kind_or_filter_field_that_was_not_declared_is_refused() {
    let index = index().await;
    let key = key(&index, "a");

    let refused = search(&index, &key, SearchGroup::new("recipe", 10)).await;
    assert!(
        matches!(&refused, Err(SearchError::UnknownKind { kind }) if kind == "recipe"),
        "{refused:?}"
    );

    let group = SearchGroup::new("article", 10).with_filter(SearchFilter::equals("author", "ada"));
    let refused = search(&index, &key, group).await;
    assert!(
        matches!(
            &refused,
            Err(SearchError::UnknownFilterField { kind, field })
                if kind == "article" && field == "author"
        ),
        "{refused:?}"
    );
}

#[tokio::test]
async fn clones_share_one_index() {
    let index = index().await;
    let key = key(&index.clone(), "a");
    let found = search(&index, &key, SearchGroup::new("article", 10)).await;
    assert_eq!(found.expect("an answer")[0].len(), 1);
}

#[tokio::test]
#[traced_test]
async fn no_log_or_debug_output_holds_a_key_the_words_or_a_documents_text() {
    let index = index().await;
    let key = key(&index, "a");
    let forged = TenantKey::new(SecretString::new("forged-key-value".to_owned()));
    let group = || SearchGroup::new("article", 10);
    search(&index, &key, group()).await.expect("an answer");
    let refused = search(&index, &forged, group()).await.expect_err("forged");
    index.advance(MINUTE);
    let expired = search(&index, &key, group()).await.expect_err("expired");

    assert!(logs_contain("tenant key minted"));
    assert!(logs_contain("group searched"));
    for secret in [key.value().expose(), "forged-key-value", "lantern"] {
        assert!(!logs_contain(secret), "{secret} was logged");
        let printed = format!("{key:?} {forged:?} {refused:?} {refused} {expired:?} {expired}");
        assert!(!printed.contains(secret), "{secret} was printed: {printed}");
    }
}
