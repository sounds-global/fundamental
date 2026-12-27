//! The gate's update rule is asked for every update of a writer, with the document before and
//! after it, and an update it refuses changes nothing.

mod support;

use fundamental_yrs::hub::DocumentAccess;
use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use support::{Client, document, empty_state_vector, gated_hub};

fn status(answer: &ServerMessage) -> ReplyStatus {
    match answer {
        ServerMessage::Answer { status, .. } => *status,
        other => panic!("not an answer: {other:?}"),
    }
}

fn pair(before: &str, after: &str) -> (String, String) {
    (before.to_owned(), after.to_owned())
}

#[tokio::test]
async fn a_refused_update_changes_nothing_and_the_sender_is_told_with_its_number() {
    let (hub, store, _gate) = gated_hub(|builder| builder);
    let (mut ada, mut muted) = (Client::new(Some("ada"), 1), Client::new(Some("muted"), 2));
    ada.open(&hub, document(7)).await;
    muted.open(&hub, document(7)).await;

    let answer = muted.write(&hub, document(7), "lost words").await;

    let mut late = Client::new(Some("grace"), 3);
    late.open(&hub, document(7)).await;
    let told = ServerMessage::answer(muted.last_request(), ReplyStatus::Refused);
    assert_eq!(
        (
            answer,
            late.text(),
            store.kept(document(7)).await,
            ada.catch_up()
        ),
        (told, String::new(), 0, vec![])
    );
}

#[tokio::test]
async fn a_gate_that_changes_its_answer_is_asked_for_every_update() {
    let (hub, _store, gate) = gated_hub(|builder| builder);
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;

    let first = ada.write(&hub, document(7), "one ").await;
    gate.set("ada", DocumentAccess::Read);
    let second = ada.write(&hub, document(7), "two").await;
    gate.set("ada", DocumentAccess::Write);
    let all = ada.since(&empty_state_vector());
    let third = ada.update(&hub, document(7), &all).await;

    assert_eq!(
        [first, second, third].map(|answer| status(&answer)),
        [
            ReplyStatus::Acknowledged,
            ReplyStatus::Refused,
            ReplyStatus::Acknowledged
        ]
    );
    assert_eq!(gate.asked().len(), 3);
}

#[tokio::test]
async fn a_reader_is_refused_on_every_update_without_asking_the_update_rule() {
    let (hub, _store, gate) = gated_hub(|builder| builder);
    let mut reader = Client::new(Some("reader"), 1);
    reader.open(&hub, document(7)).await;

    let first = reader.write(&hub, document(7), "one ").await;
    let second = reader.write(&hub, document(7), "two").await;

    assert_eq!(
        [first, second].map(|answer| status(&answer)),
        [ReplyStatus::Refused, ReplyStatus::Refused]
    );
    assert_eq!(gate.asked(), vec![]);
}

#[tokio::test]
async fn the_gate_sees_before_and_after_and_cannot_change_either() {
    let (hub, _store, gate) = gated_hub(|builder| builder);
    let (mut ada, mut muted) = (Client::new(Some("ada"), 1), Client::new(Some("muted"), 2));
    ada.open(&hub, document(7)).await;
    ada.write(&hub, document(7), "one ").await;
    muted.open(&hub, document(7)).await;

    muted.write(&hub, document(7), "two").await;

    // What the gate saw as `after` was a copy: the hub's document does not hold "two".
    let mut late = Client::new(Some("grace"), 3);
    late.open(&hub, document(7)).await;
    assert_eq!(gate.asked(), [pair("", "one "), pair("one ", "one two")]);
    assert_eq!(late.text(), "one ");
}
