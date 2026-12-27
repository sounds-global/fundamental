//! Presence: a client's cursor goes to the others who have the document open, under the
//! identity the app gives for its principal, and never to the store.

mod support;

use fundamental_yrs::wire::{ClientMessage, EncodedBytes, ReplyStatus, ServerMessage};
use serde_json::{Value, json};
use support::{Client, CountingStore, Hub, document, gated_hub, hub, hub_built};

/// What the others see of `name` with its cursor at `cursor`.
fn shown(name: &str, cursor: u32) -> Value {
    json!({
        "cursor": cursor,
        "user": {
            "id": format!("id-of-{name}"),
            "name": name,
            "color": format!("colour-of-{name}"),
        },
    })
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

async fn opened() -> (Hub, CountingStore, Client, Client) {
    let (hub, store) = hub();
    let (ada, grace) = ada_and_grace(&hub).await;
    (hub, store, ada, grace)
}

#[tokio::test]
async fn a_second_client_sees_the_first_and_a_third_sees_both_on_opening() {
    let (hub, _store, mut ada, mut grace) = opened().await;

    ada.show(&hub, document(7), &cursor(5)).await;
    let seen_by_grace = grace.presences();
    grace.show(&hub, document(7), &cursor(9)).await;
    let mut carol = Client::new(Some("carol"), 3);
    carol.open(&hub, document(7)).await;

    assert_eq!(seen_by_grace, [[(1, shown("ada", 5))]]);
    assert_eq!(
        carol.presences(),
        [[(1, shown("ada", 5)), (2, shown("grace", 9))]]
    );
}

#[tokio::test]
async fn a_client_that_sends_another_identity_is_shown_under_its_own() {
    let (hub, _store, mut ada, mut grace) = opened().await;
    let as_grace = json!({
        "cursor": 5,
        "user": { "id": "id-of-grace", "name": "grace", "color": "colour-of-grace" },
    });

    ada.show(&hub, document(7), &as_grace).await;

    assert_eq!(grace.presences(), [[(1, shown("ada", 5))]]);
}

#[tokio::test]
async fn one_person_with_two_connections_has_two_cursors_and_one_identity() {
    let (hub, _store, mut laptop, mut grace) = opened().await;
    let mut phone = Client::new(Some("ada"), 3);
    phone.open(&hub, document(7)).await;

    laptop.show(&hub, document(7), &cursor(5)).await;
    phone.show(&hub, document(7), &cursor(8)).await;

    assert_eq!(
        grace.presences(),
        [[(1, shown("ada", 5))], [(3, shown("ada", 8))]]
    );
}

#[tokio::test]
async fn presence_writes_nothing_to_the_store() {
    let (hub, store, mut ada, _grace) = opened().await;

    let answer = ada.show(&hub, document(7), &cursor(5)).await;

    assert_eq!(
        (status(&answer), store.kept(document(7)).await),
        (ReplyStatus::Acknowledged, 0)
    );
}

#[tokio::test]
async fn presence_reaches_only_the_subscribers_of_its_document() {
    let (hub, _store, mut ada, _grace) = opened().await;
    let mut elsewhere = Client::new(Some("carol"), 3);
    elsewhere.open(&hub, document(8)).await;

    ada.show(&hub, document(7), &cursor(5)).await;

    assert_eq!(elsewhere.presences(), Vec::<support::Shown>::new());
}

#[tokio::test]
async fn presence_bytes_that_declare_more_than_they_hold_are_refused() {
    let (hub, _store, mut ada, mut grace) = opened().await;
    // A count of 2^32 - 1 states, and none after it.
    let presence = EncodedBytes::encode(&[0xff, 0xff, 0xff, 0xff, 0x0f]);

    let answer = ada
        .ask(&hub, |request_id| ClientMessage::Presence {
            request_id,
            document: document(7),
            presence,
        })
        .await;

    assert_eq!(
        (status(&answer), grace.presences()),
        (ReplyStatus::Refused, vec![])
    );
}

#[tokio::test]
async fn a_presence_of_another_connections_client_is_refused() {
    let (hub, _store, mut ada, mut grace) = opened().await;
    ada.show(&hub, document(7), &cursor(5)).await;

    let answer = grace.show_as(&hub, document(7), 1, &Value::Null).await;

    assert_eq!(
        (status(&answer), ada.presences()),
        (ReplyStatus::Refused, vec![])
    );
}

#[tokio::test]
async fn a_presence_over_the_size_limit_is_refused() {
    let (hub, _store) = hub_built(|builder| builder.max_presence_bytes(16));
    let (mut ada, mut grace) = ada_and_grace(&hub).await;

    let answer = ada.show(&hub, document(7), &cursor(123_456)).await;

    assert_eq!(
        (status(&answer), grace.presences()),
        (ReplyStatus::Refused, vec![])
    );
}

#[tokio::test]
async fn a_presence_on_a_document_that_is_not_open_is_answered_closed() {
    let (hub, _store, _gate) = gated_hub(|builder| builder);
    let mut ada = Client::new(Some("ada"), 1);

    let answer = ada.show(&hub, document(7), &cursor(5)).await;

    assert_eq!(status(&answer), ReplyStatus::Closed);
}
