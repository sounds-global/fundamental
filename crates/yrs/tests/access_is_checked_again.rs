//! `recheck`: after access to a document changed, the hub asks the gate again for everyone
//! who has it open, closes it for those who may no longer read and takes writing away from
//! those who may only read.

mod support;

use fundamental_yrs::hub::DocumentAccess;
use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use serde_json::{Value, json};
use support::{Client, CountingStore, Hub, NamedGate, Shown, document, gated_hub};
use tracing_test::traced_test;

fn cursor(at: u32) -> Value {
    json!({ "cursor": at })
}

fn status(answer: &ServerMessage) -> ReplyStatus {
    match answer {
        ServerMessage::Answer { status, .. } => *status,
        other => panic!("not an answer: {other:?}"),
    }
}

/// Ada (Yjs client 1) and Grace (Yjs client 2) with document 7 open on one hub, each shown
/// to the other.
async fn opened() -> (Hub, CountingStore, NamedGate, Client, Client) {
    let (hub, store, gate) = gated_hub(|builder| builder);
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;
    ada.show(&hub, document(7), &cursor(5)).await;
    grace.show(&hub, document(7), &cursor(9)).await;
    ada.presences();
    grace.presences();
    (hub, store, gate, ada, grace)
}

#[tokio::test]
async fn after_recheck_a_person_without_access_gets_no_update_and_no_presence_and_leaves_the_others_presence()
 {
    let (hub, _store, gate, mut ada, mut grace) = opened().await;

    gate.set("ada", DocumentAccess::No);
    hub.recheck(document(7)).await;
    let told_ada = ada.closed_out();
    let seen_by_grace = grace.presences();
    grace.write(&hub, document(7), "hello").await;
    grace.show(&hub, document(7), &cursor(10)).await;
    let mut carol = Client::new(Some("carol"), 3);
    carol.open(&hub, document(7)).await;

    assert_eq!(told_ada, [document(7)]);
    assert_eq!(seen_by_grace, [[(1, Value::Null)]]);
    assert_eq!(
        (ada.catch_up(), ada.presences(), ada.closed_out()),
        (vec![], vec![], vec![])
    );
    assert_eq!(
        carol.presences().concat(),
        [(
            2,
            json!({
                "cursor": 10,
                "user": { "id": "id-of-grace", "name": "grace", "color": "colour-of-grace" },
            })
        )]
    );
}

#[tokio::test]
async fn after_recheck_a_person_without_access_is_answered_closed_as_for_a_document_never_opened() {
    let (hub, store, gate, mut ada, _grace) = opened().await;

    gate.set("ada", DocumentAccess::No);
    hub.recheck(document(7)).await;
    let written = ada.write(&hub, document(7), "hello").await;
    let shown = ada.show(&hub, document(7), &cursor(6)).await;

    assert_eq!(
        (
            status(&written),
            status(&shown),
            store.kept(document(7)).await
        ),
        (ReplyStatus::Closed, ReplyStatus::Closed, 0)
    );
}

#[tokio::test]
async fn after_recheck_a_reader_can_no_longer_write() {
    let (hub, store, gate, mut ada, mut grace) = opened().await;

    gate.set("ada", DocumentAccess::Read);
    hub.recheck(document(7)).await;
    let written = ada.write(&hub, document(7), "hello").await;
    grace.write(&hub, document(7), "world").await;

    assert_eq!(
        (status(&written), store.kept(document(7)).await),
        (ReplyStatus::Refused, 1)
    );
    // Ada still reads, is still shown, and was not asked of the update rule.
    assert_eq!(
        (ada.catch_up(), ada.closed_out(), grace.presences()),
        (vec![document(7)], vec![], Vec::<Shown>::new())
    );
    assert_eq!(gate.asked().len(), 1);
}

#[tokio::test]
async fn after_recheck_those_who_may_still_write_notice_nothing() {
    let (hub, store, _gate, mut ada, mut grace) = opened().await;

    hub.recheck(document(7)).await;
    let written = ada.write(&hub, document(7), "hello").await;

    assert_eq!(
        (status(&written), store.kept(document(7)).await),
        (ReplyStatus::Acknowledged, 1)
    );
    assert_eq!(
        (grace.catch_up(), grace.presences(), grace.closed_out()),
        (vec![document(7)], vec![], vec![])
    );
}

#[tokio::test]
async fn a_document_everyone_was_closed_out_of_leaves_memory() {
    let (hub, store, gate, mut ada, mut grace) = opened().await;
    let loads = store.loads();

    gate.set("ada", DocumentAccess::No);
    gate.set("grace", DocumentAccess::No);
    hub.recheck(document(7)).await;
    gate.set("ada", DocumentAccess::Write);
    ada.open(&hub, document(7)).await;

    assert_eq!(
        (grace.closed_out(), store.loads() - loads),
        (vec![document(7)], 1)
    );
}

#[tokio::test]
async fn a_recheck_of_a_document_nobody_has_open_does_nothing() {
    let (hub, store, _gate) = gated_hub(|builder| builder);

    hub.recheck(document(7)).await;

    assert_eq!(store.loads(), 0);
}

#[traced_test]
#[tokio::test]
async fn a_gate_that_fails_at_a_recheck_closes_the_connection_out_and_is_logged_once() {
    let (hub, _store, gate) = gated_hub(|builder| builder);
    // `unknown` is let in once, and the gate fails for it from then on.
    let mut unknown = Client::new(Some("unknown"), 1);
    gate.set("unknown", DocumentAccess::Write);
    unknown.open(&hub, document(7)).await;
    gate.unset("unknown");

    hub.recheck(document(7)).await;

    assert_eq!(unknown.closed_out(), [document(7)]);
    logs_assert(|lines: &[&str]| {
        let errors = lines
            .iter()
            .filter(|line| line.contains("the hub could not do what was asked"))
            .count();
        (errors == 1)
            .then_some(())
            .ok_or_else(|| format!("{errors} error events"))
    });
}
