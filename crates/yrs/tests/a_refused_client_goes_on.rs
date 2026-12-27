//! A refusal ends nothing for a client that may read: it opens again, gets the hub's state and
//! goes on. A person who may not read is told the same about every document, and an open that
//! fails leaves the connection without the document.

mod support;

use fundamental_yrs::hub::DocumentAccess;
use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use support::{Client, Hub, NamedGate, document, gated_hub};

/// Ada and Grace with document 7 open on one hub, and the hub's gate.
async fn ada_and_grace() -> (Hub, NamedGate, Client, Client) {
    let (hub, _store, gate) = gated_hub(|builder| builder);
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;
    (hub, gate, ada, grace)
}

/// What a stranger is answered who opens `number` and then sends it an update.
async fn stranger_asks(hub: &Hub, number: u128) -> [ServerMessage; 2] {
    let mut stranger = Client::new(Some("stranger"), 9);
    let opened = stranger.open(hub, document(number)).await;
    let written = stranger.write(hub, document(number), "words").await;
    [opened, written]
}

#[tokio::test]
async fn after_a_refusal_the_client_fetches_the_servers_state_and_goes_on() {
    let (hub, gate, mut ada, mut grace) = ada_and_grace().await;
    ada.write(&hub, document(7), "kept ").await;
    gate.set("ada", DocumentAccess::Read);
    ada.write(&hub, document(7), "draft").await;
    gate.set("ada", DocumentAccess::Write);

    let opened = ada.open(&hub, document(7)).await;
    let ServerMessage::Answer {
        status: ReplyStatus::Acknowledged,
        state_vector: Some(theirs),
        ..
    } = opened
    else {
        panic!("the open is not acknowledged with the hub's state: {opened:?}");
    };
    let lacking = ada.since(&theirs.decode(64).expect("base64"));
    let sent = ada.update(&hub, document(7), &lacking).await;

    grace.catch_up();
    let acknowledged = ServerMessage::answer(ada.last_request(), ReplyStatus::Acknowledged);
    assert_eq!(
        (sent, grace.text()),
        (acknowledged, "kept draft".to_owned())
    );
}

#[tokio::test]
async fn a_refusal_without_read_access_equals_an_unknown_document() {
    let (hub, _gate, mut ada, _grace) = ada_and_grace().await;
    ada.write(&hub, document(7), "words nobody else may know of")
        .await;

    let written_in = stranger_asks(&hub, 7).await;
    let unknown = stranger_asks(&hub, 8).await;

    assert_eq!(written_in, unknown);
    assert_eq!(
        unknown,
        [1, 2].map(|request_id| ServerMessage::answer(request_id, ReplyStatus::Closed))
    );
}

#[tokio::test]
async fn an_open_again_that_the_gate_refuses_ends_the_earlier_subscription() {
    let (hub, gate, mut ada, mut grace) = ada_and_grace().await;
    gate.set("grace", DocumentAccess::No);

    let opened = grace.open(&hub, document(7)).await;
    ada.write(&hub, document(7), "not for grace").await;

    let closed = ServerMessage::answer(grace.last_request(), ReplyStatus::Closed);
    assert_eq!((opened, grace.catch_up()), (closed, vec![]));
}

#[tokio::test]
async fn an_open_again_with_a_bad_state_vector_ends_the_earlier_subscription() {
    let (hub, _gate, mut ada, mut grace) = ada_and_grace().await;

    let opened = grace.open_with(&hub, document(7), &[255]).await;
    ada.write(&hub, document(7), "not for grace").await;

    let closed = ServerMessage::answer(grace.last_request(), ReplyStatus::Closed);
    assert_eq!((opened, grace.catch_up()), (closed, vec![]));
}
