//! `DocumentHubBuilder::max_message_bytes` bounds the update and the state vector of a client:
//! one of exactly that many bytes passes, and one byte more is refused.

mod support;

use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use support::{Client, document, hub_with_limit};

fn status(answer: &ServerMessage) -> ReplyStatus {
    match answer {
        ServerMessage::Answer { status, .. } => *status,
        other => panic!("not an answer: {other:?}"),
    }
}

/// Ada, whose editor already holds a few words, so her state vector is three bytes.
fn ada_with_words() -> Client {
    let ada = Client::new(Some("ada"), 1);
    ada.typed("a few words");
    assert_eq!(ada.state_vector().len(), 3);
    ada
}

#[tokio::test]
async fn a_state_vector_of_exactly_the_limit_opens() {
    let mut ada = ada_with_words();
    let (hub, _store) = hub_with_limit(3);

    let opened = ada.open(&hub, document(7)).await;

    assert_eq!(status(&opened), ReplyStatus::Acknowledged);
}

#[tokio::test]
async fn a_state_vector_one_byte_over_the_limit_does_not_open() {
    let mut ada = ada_with_words();
    let (hub, _store) = hub_with_limit(2);

    let opened = ada.open(&hub, document(7)).await;

    assert_eq!(status(&opened), ReplyStatus::Closed);
}

#[tokio::test]
async fn an_update_of_exactly_the_limit_is_acknowledged() {
    let mut ada = Client::new(Some("ada"), 1);
    let update = ada.typed("a few words");
    let (hub, _store) = hub_with_limit(update.len());
    ada.open(&hub, document(7)).await;

    let answer = ada.update(&hub, document(7), &update).await;

    assert_eq!(status(&answer), ReplyStatus::Acknowledged);
}

#[tokio::test]
async fn an_update_one_byte_over_the_limit_is_refused() {
    let mut ada = Client::new(Some("ada"), 1);
    let update = ada.typed("a few words");
    let (hub, _store) = hub_with_limit(update.len() - 1);
    ada.open(&hub, document(7)).await;

    let answer = ada.update(&hub, document(7), &update).await;

    assert_eq!(status(&answer), ReplyStatus::Refused);
}
