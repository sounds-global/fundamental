//! A gate or a store that fails refuses the message it was asked for, and leaves the document,
//! the store and the other clients as they were.

mod support;

use fundamental_yrs::DocumentStore;
use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use support::{Client, CountingStore, Hub, document, hub};

/// Ada and a writer have document 7 open, and the writer's "lost words" met a failure.
struct FailedWrite {
    hub: Hub,
    store: CountingStore,
    ada: Client,
    writer: Client,
    answer: ServerMessage,
}

/// `writer` writes while the store fails every append, when `appends_fail`.
async fn failed_write(writer: &'static str, appends_fail: bool) -> FailedWrite {
    let (hub, store) = hub();
    let (mut ada, mut writer) = (Client::new(Some("ada"), 1), Client::new(Some(writer), 2));
    ada.open(&hub, document(7)).await;
    writer.open(&hub, document(7)).await;
    if appends_fail {
        store.set_unavailable(true);
    }
    let answer = writer.write(&hub, document(7), "lost words").await;
    FailedWrite {
        hub,
        store,
        ada,
        writer,
        answer,
    }
}

fn answer(client: &Client, status: ReplyStatus) -> ServerMessage {
    ServerMessage::answer(client.last_request(), status)
}

#[tokio::test]
async fn an_open_the_gate_fails_on_is_answered_closed_before_anything_is_loaded() {
    let (hub, store) = hub();
    let mut unknown = Client::new(Some("unknown"), 1);

    let opened = unknown.open(&hub, document(7)).await;

    assert_eq!(opened, answer(&unknown, ReplyStatus::Closed));
    assert_eq!(store.loads(), 0);
}

#[tokio::test]
async fn an_update_the_gate_fails_on_is_refused_with_its_number() {
    let failed = failed_write("unchecked", false).await;

    assert_eq!(failed.answer, answer(&failed.writer, ReplyStatus::Refused));
}

#[tokio::test]
async fn an_update_the_gate_fails_on_reaches_no_other_client() {
    let mut failed = failed_write("unchecked", false).await;

    assert!(failed.ada.catch_up().is_empty());
}

#[tokio::test]
async fn an_update_the_gate_fails_on_is_not_kept() {
    let failed = failed_write("unchecked", false).await;

    assert_eq!(failed.store.kept(document(7)).await, 0);
}

#[tokio::test]
async fn an_update_the_gate_fails_on_leaves_the_hubs_document_as_it_was() {
    let failed = failed_write("unchecked", false).await;
    let mut late = Client::new(Some("grace"), 3);

    late.open(&failed.hub, document(7)).await;

    assert_eq!(late.text(), "");
}

#[tokio::test]
async fn an_open_the_store_fails_to_load_is_answered_closed() {
    let (hub, store) = hub();
    store.set_unavailable(true);
    let mut ada = Client::new(Some("ada"), 1);

    let opened = ada.open(&hub, document(7)).await;

    assert_eq!(opened, answer(&ada, ReplyStatus::Closed));
}

#[tokio::test]
async fn an_open_of_a_stored_log_that_is_no_update_is_answered_closed() {
    let (hub, store) = hub();
    store.append(document(7), &[255]).await.expect("an append");
    let mut ada = Client::new(Some("ada"), 1);

    let opened = ada.open(&hub, document(7)).await;

    assert_eq!(opened, answer(&ada, ReplyStatus::Closed));
}

#[tokio::test]
async fn an_update_the_store_fails_to_append_is_refused_with_its_number() {
    let failed = failed_write("grace", true).await;

    assert_eq!(failed.answer, answer(&failed.writer, ReplyStatus::Refused));
}

#[tokio::test]
async fn an_update_the_store_fails_to_append_reaches_no_other_client() {
    let mut failed = failed_write("grace", true).await;

    assert!(failed.ada.catch_up().is_empty());
}

#[tokio::test]
async fn an_update_the_store_fails_to_append_leaves_the_hubs_document_as_it_was() {
    let failed = failed_write("grace", true).await;
    let mut late = Client::new(Some("carol"), 3);

    late.open(&failed.hub, document(7)).await;

    assert_eq!(late.text(), "");
}
