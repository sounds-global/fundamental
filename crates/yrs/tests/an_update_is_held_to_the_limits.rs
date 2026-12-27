//! `DocumentLimits` bounds an update and the document after it. What is over a limit, or
//! declares more than its bytes hold, is refused before the gate is asked; an update that only
//! takes away is the gate's to judge.

mod support;

use fundamental_yrs::hub::DocumentLimits;
use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use support::{Client, CountingStore, Hub, NamedGate, document, gated_hub};

fn status(answer: &ServerMessage) -> ReplyStatus {
    match answer {
        ServerMessage::Answer { status, .. } => *status,
        other => panic!("not an answer: {other:?}"),
    }
}

/// A hub held to `limits` with Ada's document 7 open on it.
async fn limited(limits: DocumentLimits) -> (Hub, CountingStore, NamedGate, Client) {
    let (hub, store, gate) = gated_hub(|builder| builder.limits(limits));
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;
    (hub, store, gate, ada)
}

#[tokio::test]
async fn an_update_above_a_limit_is_refused_before_the_gate_is_asked() {
    let ada = Client::new(Some("ada"), 1);
    let update = ada.typed("a few words");
    let limits = DocumentLimits::default().max_update_bytes(update.len() - 1);
    let (hub, store, gate, mut ada) = limited(limits).await;

    let answer = ada.update(&hub, document(7), &update).await;

    assert_eq!(
        (status(&answer), gate.asked(), store.kept(document(7)).await),
        (ReplyStatus::Refused, vec![], 0)
    );
}

#[tokio::test]
async fn an_update_of_exactly_the_limit_is_acknowledged() {
    let ada = Client::new(Some("ada"), 1);
    let update = ada.typed("a few words");
    let limits = DocumentLimits::default().max_update_bytes(update.len());
    let (hub, _store, _gate, mut ada) = limited(limits).await;

    let answer = ada.update(&hub, document(7), &update).await;

    assert_eq!(status(&answer), ReplyStatus::Acknowledged);
}

#[tokio::test]
async fn a_small_update_that_makes_a_very_large_document_is_refused() {
    // Each update is about 45 bytes, and the document grows by 30 with each.
    let limits = DocumentLimits::default()
        .max_update_bytes(64)
        .max_document_bytes(90);
    let (hub, store, gate, mut ada) = limited(limits).await;
    let words = "thirty letters make this line ";

    let mut answers = Vec::new();
    for _ in 0..3 {
        answers.push(status(&ada.write(&hub, document(7), words).await));
    }

    assert_eq!(
        answers,
        [
            ReplyStatus::Acknowledged,
            ReplyStatus::Acknowledged,
            ReplyStatus::Refused
        ]
    );
    assert_eq!((gate.asked().len(), store.kept(document(7)).await), (2, 2));
}

#[tokio::test]
async fn a_few_bytes_that_declare_billions_of_entries_are_refused_before_the_gate() {
    let (hub, store, gate, mut ada) = limited(DocumentLimits::default()).await;
    // One writer whose blocks are counted as 2^32 - 1.
    let billions = [1, 0xff, 0xff, 0xff, 0xff, 0x0f, 5, 0];

    let answer = ada.update(&hub, document(7), &billions).await;

    assert_eq!(
        (status(&answer), gate.asked(), store.kept(document(7)).await),
        (ReplyStatus::Refused, vec![], 0)
    );
}

#[tokio::test]
async fn an_update_that_deletes_everything_reaches_the_gate() {
    let (hub, _store, gate, mut ada) = limited(DocumentLimits::default()).await;
    ada.write(&hub, document(7), "all of it").await;
    let erased = ada.erased();

    let answer = ada.update(&hub, document(7), &erased).await;

    let seen = ("all of it".to_owned(), String::new());
    assert_eq!(
        (status(&answer), gate.asked().last()),
        (ReplyStatus::Acknowledged, Some(&seen))
    );
}
