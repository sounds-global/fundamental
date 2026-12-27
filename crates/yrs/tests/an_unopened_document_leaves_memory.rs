//! A hub keeps a document in memory only while a connection has it open: after the last one
//! closed it, was lost or failed to open it, the next open loads it from the store again.

mod support;

use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use support::{Client, document, hub};

#[tokio::test]
async fn a_document_somebody_has_open_is_loaded_once() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;

    grace.open(&hub, document(7)).await;

    assert_eq!(store.loads(), 1);
}

#[tokio::test]
async fn a_document_nobody_has_open_is_dropped_and_loads_again_on_the_next_open() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    ada.write(&hub, document(7), "kept words").await;

    ada.close(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;

    assert_eq!(store.loads(), 2);
    assert_eq!(grace.text(), "kept words");
}

#[tokio::test]
async fn two_opens_of_one_document_at_once_share_one_load() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    let load = store.hold_loads().await;

    tokio::join!(
        ada.open(&hub, document(7)),
        grace.open(&hub, document(7)),
        async { drop(load) }
    );

    assert_eq!(store.loads(), 1);
}

#[tokio::test]
async fn a_load_that_fails_gives_its_place_back_and_the_next_open_loads_again() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    ada.write(&hub, document(7), "kept words").await;
    ada.close(&hub, document(7)).await;
    store.set_unavailable(true);
    let failed = grace.open(&hub, document(7)).await;
    store.set_unavailable(false);

    grace.open(&hub, document(7)).await;

    assert_eq!(failed, ServerMessage::answer(1, ReplyStatus::Closed));
    assert_eq!(store.loads(), 3);
    assert_eq!(grace.text(), "kept words");
}

#[tokio::test]
async fn a_document_one_of_two_closed_stays_in_memory() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;

    ada.close(&hub, document(7)).await;
    Client::new(Some("lin"), 3).open(&hub, document(7)).await;

    assert_eq!(store.loads(), 1);
}

#[tokio::test]
async fn the_documents_of_a_lost_connection_are_dropped_and_load_again() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    ada.open(&hub, document(8)).await;
    ada.write(&hub, document(8), "kept words").await;

    ada.reconnect(&hub).await;
    grace.open(&hub, document(7)).await;
    grace.open(&hub, document(8)).await;

    assert_eq!(store.loads(), 4);
    assert_eq!(grace.text(), "kept words");
}

#[tokio::test]
async fn a_lost_connection_is_sent_nothing_more() {
    let (hub, _store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;

    let lost = ada.reconnect(&hub).await;
    grace.write(&hub, document(7), "unseen").await;

    assert_eq!(lost.received(), None);
}

#[tokio::test]
async fn a_document_whose_only_open_failed_is_dropped() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));

    ada.open_with(&hub, document(7), &[0xff]).await;
    grace.open(&hub, document(7)).await;

    assert_eq!(store.loads(), 2);
}
