//! One connection may open a bounded number of documents, and a message above the size bound
//! is refused by its length, before anything in it is decoded.

mod support;

use fundamental_yrs::wire::{ClientMessage, EncodedBytes, ReplyStatus, ServerMessage};
use serde_json::from_str;
use support::{Client, Hub, document, hub_built, hub_with_limit};
use tracing_test::traced_test;

fn status(answer: &ServerMessage) -> ReplyStatus {
    match answer {
        ServerMessage::Answer { status, .. } => *status,
        other => panic!("not an answer: {other:?}"),
    }
}

/// A hub that lets one connection have two documents open, and ada with documents 1 and 2 open.
async fn ada_at_the_bound() -> (Hub, Client) {
    let (hub, _store) = hub_built(|builder| builder.max_open_documents(2));
    let mut ada = Client::new(Some("ada"), 1);
    for number in [1, 2] {
        let opened = ada.open(&hub, document(number)).await;
        assert_eq!(status(&opened), ReplyStatus::Acknowledged);
    }
    (hub, ada)
}

#[tokio::test]
async fn one_connection_opens_a_bounded_number_of_documents() {
    let (hub, mut ada) = ada_at_the_bound().await;

    let one_more = ada.open(&hub, document(3)).await;

    assert_eq!(status(&one_more), ReplyStatus::Closed);
    let update = ada.write(&hub, document(3), "unasked").await;
    assert_eq!(status(&update), ReplyStatus::Closed);
}

#[tokio::test]
async fn a_document_that_is_already_open_opens_again_at_the_bound() {
    let (hub, mut ada) = ada_at_the_bound().await;

    let again = ada.open(&hub, document(2)).await;

    assert_eq!(status(&again), ReplyStatus::Acknowledged);
}

#[tokio::test]
async fn a_connection_at_the_bound_opens_another_document_once_it_closed_one() {
    let (hub, mut ada) = ada_at_the_bound().await;

    ada.close(&hub, document(1)).await;
    let another = ada.open(&hub, document(3)).await;

    assert_eq!(status(&another), ReplyStatus::Acknowledged);
}

#[tokio::test]
async fn the_bound_is_counted_for_each_connection_on_its_own() {
    let (hub, _ada) = ada_at_the_bound().await;
    let mut grace = Client::new(Some("grace"), 2);

    let opened = grace.open(&hub, document(3)).await;

    assert_eq!(status(&opened), ReplyStatus::Acknowledged);
}

#[tokio::test]
async fn an_open_that_failed_does_not_count_toward_the_bound() {
    let (hub, _store) = hub_built(|builder| builder.max_open_documents(1));
    let mut ada = Client::new(Some("ada"), 1);

    ada.open_with(&hub, document(1), &[0xff]).await;
    let opened = ada.open(&hub, document(2)).await;

    assert_eq!(status(&opened), ReplyStatus::Acknowledged);
}

#[traced_test]
#[tokio::test]
async fn an_oversized_message_is_refused_before_decoding() {
    let (hub, _store) = hub_with_limit(3);
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;
    // Eight characters hold more than three bytes, and none of them is base64.
    let update: EncodedBytes = from_str(r#""!!!!!!!!""#).expect("a string");

    let answer = ada
        .ask(&hub, |request_id| ClientMessage::Update {
            request_id,
            document: document(7),
            update,
        })
        .await;

    assert_eq!(status(&answer), ReplyStatus::Refused);
    assert!(logs_contain("This change is too large"));
    assert!(!logs_contain("This change could not be read"));
}
