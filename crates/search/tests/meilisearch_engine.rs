//! The Meilisearch adapter against a real engine in a container; in the slow profile only.

use chrono::DateTime;
use fundamental_search::{
    Conformance, MeilisearchIndex, MeilisearchSettings, SearchDocument, SearchGroup, SearchIndex,
    SearchKind, SearchWords, TenantId, TenantKeys,
};
use fundamental_test_containers::meilisearch::MeilisearchServer;
use reqwest::Client;
use serde_json::{Value, json};
use std::time::Duration;

async fn index(server: &MeilisearchServer) -> MeilisearchIndex {
    let (_, write_key) = server
        .create_key(&["documents.*", "indexes.*", "settings.*", "tasks.get"])
        .await
        .expect("a write key");
    let (search_key_id, search_key) = server.create_key(&["search"]).await.expect("a search key");
    MeilisearchIndex::new(MeilisearchSettings {
        address: server.address().to_owned(),
        write_key,
        search_key,
        search_key_id,
    })
    .expect("an index")
}

#[tokio::test]
async fn the_adapter_passes_the_conformance_suite_on_a_real_engine() {
    let server = MeilisearchServer::shared().await.expect("a server");
    server.delete_indexes("conformance_").await.expect("empty");
    let index = index(&server).await;
    let expired = index
        .mint(&TenantId::new("acme"), Duration::ZERO)
        .expect("a key");
    Conformance::check(&index, &expired).await;
}

#[tokio::test]
async fn a_query_without_any_filter_gets_only_its_own_tenants_documents() {
    const KIND: &str = "isolation";
    let server = MeilisearchServer::shared().await.expect("a server");
    let index = index(&server).await;
    let kind = SearchKind::new(KIND, ["title"]).expect("a kind");
    index.declare(&kind).await.expect("declared");
    let documents = ["acme", "ACME", "globex"].map(|tenant| {
        SearchDocument::new(KIND, tenant, TenantId::new(tenant), DateTime::UNIX_EPOCH)
            .with_field("title", "lantern")
    });
    index.upsert(&documents).await.expect("written");
    let key = index
        .mint(&TenantId::new("acme"), Duration::from_secs(60))
        .expect("a key");

    let words = SearchWords::new("").expect("words");
    let found = index
        .search(&key, &words, &[SearchGroup::new(KIND, 10)])
        .await
        .expect("an answer");
    let ids: Vec<&str> = found[0]
        .iter()
        .map(|hit| hit.document.id.as_str())
        .collect();
    assert_eq!(ids, ["acme"]);

    // The same with nothing of the adapter's in the query: the engine itself keeps the tenant.
    let answer: Value = Client::new()
        .post(format!("{}/multi-search", server.address()))
        .bearer_auth(key.value().expose())
        .json(&json!({ "queries": [{ "indexUid": KIND }] }))
        .send()
        .await
        .expect("sent")
        .json()
        .await
        .expect("an answer");
    let hits = answer["results"][0]["hits"].as_array().expect("hits");
    assert_eq!(hits.len(), 1, "{answer}");
    assert_eq!(hits[0]["_tenant"], "acme");
}
