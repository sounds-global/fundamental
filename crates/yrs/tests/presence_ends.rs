//! Presence ends: a connection that closed is gone for the others at once, a silent one 30
//! seconds of the hub's clock after its last sign of life, and nobody takes away the presence
//! of another.

mod support;

use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use serde_json::{Value, json};
use std::time::Duration;
use support::{Client, Hub, Shown, document, timed_hub};

/// One push that shows Ada (Yjs client 1) with her cursor at `cursor`.
fn ada_at(cursor: u32) -> Shown {
    let user = json!({ "id": "id-of-ada", "name": "ada", "color": "colour-of-ada" });
    vec![(1, json!({ "cursor": cursor, "user": user }))]
}

/// One push that takes away what the Yjs client `client` showed.
fn gone(client: u64) -> Shown {
    vec![(client, Value::Null)]
}

fn cursor(at: u32) -> Value {
    json!({ "cursor": at })
}

fn status(answer: &ServerMessage) -> ReplyStatus {
    match answer {
        ServerMessage::Answer { status, .. } => *status,
        other => panic!("not an answer: {other:?}"),
    }
}

/// Ada (Yjs client 1) and Grace (Yjs client 2) with document 7 open on one hub.
async fn ada_and_grace(hub: &Hub) -> (Client, Client) {
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(hub, document(7)).await;
    grace.open(hub, document(7)).await;
    (ada, grace)
}

#[tokio::test]
async fn a_closed_connection_is_gone_at_once_and_a_silent_one_after_thirty_seconds() {
    let (hub, _store, clock) = timed_hub();
    let (mut ada, mut grace) = ada_and_grace(&hub).await;
    let mut carol = Client::new(Some("carol"), 3);
    carol.open(&hub, document(7)).await;
    ada.show(&hub, document(7), &cursor(5)).await;
    carol.show(&hub, document(7), &cursor(9)).await;
    grace.presences();

    ada.reconnect(&hub).await;
    let once_ada_closed = grace.presences();
    clock.advance(Duration::from_millis(29_999));
    hub.tick().await;
    let too_soon = grace.presences();
    clock.advance(Duration::from_millis(1));
    hub.tick().await;
    let after_thirty_seconds = grace.presences();
    hub.tick().await;
    let after_that = grace.presences();

    assert_eq!(
        (once_ada_closed, too_soon, after_thirty_seconds, after_that),
        (vec![gone(1)], vec![], vec![gone(3)], vec![])
    );
}

#[tokio::test]
async fn a_connection_that_closed_its_document_is_gone_at_once() {
    let (hub, _store, _clock) = timed_hub();
    let (mut ada, mut grace) = ada_and_grace(&hub).await;
    ada.show(&hub, document(7), &cursor(5)).await;
    grace.presences();

    ada.close(&hub, document(7)).await;

    assert_eq!(grace.presences(), [gone(1)]);
}

#[tokio::test]
async fn a_connection_that_showed_nothing_leaves_without_a_word() {
    let (hub, _store, _clock) = timed_hub();
    let (mut ada, mut grace) = ada_and_grace(&hub).await;

    ada.reconnect(&hub).await;

    assert_eq!(grace.presences(), Vec::<Shown>::new());
}

#[tokio::test]
async fn a_held_presence_of_a_connection_that_left_is_never_sent() {
    let (hub, _store, clock) = timed_hub();
    let (mut ada, mut grace) = ada_and_grace(&hub).await;
    ada.show(&hub, document(7), &cursor(1)).await;
    ada.show(&hub, document(7), &cursor(2)).await;

    ada.reconnect(&hub).await;
    clock.advance(Duration::from_millis(50));
    hub.tick().await;

    assert_eq!(grace.presences(), [ada_at(1), gone(1)]);
}

#[tokio::test]
async fn a_held_presence_of_a_connection_that_went_silent_is_never_sent() {
    let (hub, _store, clock) = timed_hub();
    let (mut ada, mut grace) = ada_and_grace(&hub).await;
    ada.show(&hub, document(7), &cursor(1)).await;
    ada.show(&hub, document(7), &cursor(2)).await;

    clock.advance(Duration::from_secs(30));
    hub.tick().await;

    assert_eq!(grace.presences(), [ada_at(1), gone(1)]);
}

#[tokio::test]
async fn a_connection_that_writes_is_not_silent() {
    let (hub, _store, clock) = timed_hub();
    let (mut ada, mut grace) = ada_and_grace(&hub).await;
    ada.show(&hub, document(7), &cursor(5)).await;
    grace.presences();

    clock.advance(Duration::from_secs(20));
    ada.write(&hub, document(7), "hello").await;
    clock.advance(Duration::from_secs(20));
    hub.tick().await;
    let twenty_seconds_after_writing = grace.presences();
    clock.advance(Duration::from_secs(10));
    hub.tick().await;

    assert_eq!(
        (twenty_seconds_after_writing, grace.presences()),
        (vec![], vec![gone(1)])
    );
}

#[tokio::test]
async fn a_connection_that_went_silent_is_shown_again_when_it_shows_itself() {
    let (hub, _store, clock) = timed_hub();
    let (mut ada, mut grace) = ada_and_grace(&hub).await;
    ada.show(&hub, document(7), &cursor(5)).await;
    clock.advance(Duration::from_secs(30));
    hub.tick().await;
    grace.presences();

    ada.show(&hub, document(7), &cursor(6)).await;

    assert_eq!(grace.presences(), [ada_at(6)]);
}

#[tokio::test]
async fn someone_who_opens_after_a_connection_went_silent_is_not_shown_it() {
    let (hub, _store, clock) = timed_hub();
    let (mut ada, _grace) = ada_and_grace(&hub).await;
    ada.show(&hub, document(7), &cursor(5)).await;
    clock.advance(Duration::from_secs(30));
    hub.tick().await;

    let mut carol = Client::new(Some("carol"), 3);
    carol.open(&hub, document(7)).await;

    assert_eq!(carol.presences(), Vec::<Shown>::new());
}

#[tokio::test]
async fn a_connection_the_hub_ended_for_a_full_queue_is_gone_for_the_others() {
    let (hub, _store, _clock) = timed_hub();
    let mut slow = Client::with_queue(Some("ada"), 1, 2);
    slow.open(&hub, document(7)).await;
    slow.show(&hub, document(7), &cursor(5)).await;
    let (mut grace, mut carol) = (Client::new(Some("grace"), 2), Client::new(Some("carol"), 3));
    grace.open(&hub, document(7)).await;
    carol.open(&hub, document(7)).await;
    carol.presences();

    // `slow` reads nothing: the third update finds its queue of two full.
    for words in ["a", "b", "c"] {
        grace.write(&hub, document(7), words).await;
    }

    assert_eq!(
        (slow.is_connected(), carol.presences()),
        (false, vec![gone(1)])
    );
}

#[tokio::test]
async fn a_client_cannot_remove_the_presence_of_another_connection() {
    let (hub, _store, clock) = timed_hub();
    let (mut ada, mut grace) = ada_and_grace(&hub).await;
    let mut carol = Client::new(Some("carol"), 3);
    carol.open(&hub, document(7)).await;
    ada.show(&hub, document(7), &cursor(5)).await;
    carol.presences();

    let removal = grace.show_as(&hub, document(7), 1, &Value::Null).await;
    let change = grace.show_as(&hub, document(7), 1, &cursor(9)).await;
    // Ada went silent: her Yjs client is still hers.
    clock.advance(Duration::from_secs(30));
    hub.tick().await;
    let once_silent = grace.show_as(&hub, document(7), 1, &cursor(9)).await;
    let mut dave = Client::new(Some("dave"), 4);
    dave.open(&hub, document(7)).await;

    assert_eq!(
        (status(&removal), status(&change), status(&once_silent)),
        (
            ReplyStatus::Refused,
            ReplyStatus::Refused,
            ReplyStatus::Refused
        )
    );
    assert_eq!(carol.presences(), [gone(1)]);
    assert_eq!(dave.presences(), Vec::<Shown>::new());
}
