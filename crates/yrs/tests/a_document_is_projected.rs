//! The hub shows the app's projection the document after each accepted update, in the unit
//! of work that appends the update.

mod support;

use fundamental_yrs::DocumentStore as _;
use fundamental_yrs::hub::{DocumentActor, HubError};
use fundamental_yrs::wire::{ClientMessage, ReplyStatus, ServerMessage};
use serde_json::{from_value, json};
use std::time::SystemTime;
use support::{Client, Seen, document, projected_hub};
use tokio::task::yield_now;

fn status(answer: &ServerMessage) -> Option<ReplyStatus> {
    match answer {
        ServerMessage::Answer { status, .. } => Some(*status),
        _ => None,
    }
}

#[tokio::test]
async fn after_each_accepted_update_the_projection_has_seen_the_document_the_subscribers_have() {
    let (hub, _store, projection) = projected_hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;

    ada.write(&hub, document(7), "hello").await;
    grace.catch_up();
    let after_the_first = (projection.seen().len(), grace.text());
    grace.write(&hub, document(7), " world").await;
    ada.catch_up();

    assert_eq!(after_the_first, (1, "hello".to_owned()));
    let seen: Vec<_> = projection
        .seen()
        .into_iter()
        .map(|seen| seen.text)
        .collect();
    assert_eq!(seen, ["hello", "hello world"]);
    assert_eq!(ada.text(), "hello world");
    assert_eq!(grace.text(), "hello world");
}

#[tokio::test]
async fn the_actor_comes_from_the_principal_not_the_message() {
    let (hub, _store, projection) = projected_hub();
    // Grace writes with the editor number ada's client has: nothing in her message says who
    // she is, and the hub names her by her connection.
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 1));
    ada.open(&hub, document(7)).await;
    ada.write(&hub, document(7), "hello").await;
    grace.open(&hub, document(7)).await;

    grace.write(&hub, document(7), " world").await;

    let actors: Vec<_> = projection
        .seen()
        .into_iter()
        .map(|seen| seen.actor)
        .collect();
    assert_eq!(actors, ["ada", "grace"]);
}

#[tokio::test]
async fn the_projection_is_told_the_time_of_the_hubs_clock() {
    let (hub, _store, projection) = projected_hub();
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;

    ada.write(&hub, document(7), "hello").await;

    let at: Vec<_> = projection.seen().into_iter().map(|seen| seen.at).collect();
    assert_eq!(at, [SystemTime::UNIX_EPOCH]);
}

#[tokio::test]
async fn a_failed_projection_leaves_no_update_in_the_log_and_the_sender_gets_an_error() {
    let (hub, store, projection) = projected_hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;
    projection.fail(true);

    let answer = ada.write(&hub, document(7), "hello").await;

    assert_eq!(status(&answer), Some(ReplyStatus::Refused));
    assert_eq!(store.kept(document(7)).await, 0);
    assert_eq!(grace.catch_up(), []);
    let mut late = Client::new(Some("lin"), 3);
    late.open(&hub, document(7)).await;
    assert_eq!(late.text(), "", "the hub's document is as it was");
}

#[tokio::test]
async fn a_refused_update_never_reaches_the_projection() {
    let (hub, store, projection) = projected_hub();
    let mut muted = Client::new(Some("muted"), 1);
    muted.open(&hub, document(7)).await;

    let answer = muted.write(&hub, document(7), "hello").await;

    assert_eq!(status(&answer), Some(ReplyStatus::Refused));
    assert_eq!(projection.seen(), []);
    assert_eq!(store.kept(document(7)).await, 0);
}

#[tokio::test]
async fn the_last_state_is_projected_before_the_last_update_is_acknowledged() {
    let (hub, store, projection) = projected_hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;
    // Two updates at once, then a last one whose commit is held back: what the projection has
    // seen while the store holds it is what it saw before the acknowledgement.
    tokio::join!(
        ada.write(&hub, document(7), "hello"),
        grace.write(&hub, document(7), " world")
    );
    let held = store.hold().await;

    let (last, seen_before) = tokio::join!(ada.write(&hub, document(7), "!"), async {
        while projection.seen().len() < 3 {
            yield_now().await;
        }
        let seen = projection.seen();
        drop(held);
        seen
    });

    assert_eq!(status(&last), Some(ReplyStatus::Acknowledged));
    let mut late = Client::new(Some("lin"), 3);
    late.open(&hub, document(7)).await;
    let last_seen = seen_before.last().map(|seen| seen.text.clone());
    assert_eq!(last_seen, Some(late.text()));
}

#[tokio::test]
async fn a_change_applied_by_the_server_reaches_the_open_clients_and_the_projection() {
    let (hub, store, projection) = projected_hub();
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;
    let update = Client::new(None, 9).typed("from the server");

    let applied = hub.apply(document(7), &update, DocumentActor::Server).await;

    assert!(applied.is_ok(), "{applied:?}");
    assert_eq!(ada.catch_up(), [document(7)]);
    assert_eq!(ada.text(), "from the server");
    let seen = Seen {
        text: "from the server".to_owned(),
        actor: "the server",
        at: SystemTime::UNIX_EPOCH,
    };
    assert_eq!(projection.seen(), [seen]);
    assert_eq!(store.kept(document(7)).await, 1);
}

#[tokio::test]
async fn a_change_applied_to_a_document_nobody_has_open_is_kept_and_leaves_memory() {
    let (hub, store, projection) = projected_hub();
    let update = Client::new(None, 9).typed("from the server");

    let applied = hub
        .apply(document(7), &update, DocumentActor::Principal(&"ada"))
        .await;

    assert!(applied.is_ok(), "{applied:?}");
    assert_eq!(store.kept(document(7)).await, 1);
    let actors: Vec<_> = projection
        .seen()
        .into_iter()
        .map(|seen| seen.actor)
        .collect();
    assert_eq!(actors, ["ada"]);
    let loads = store.loads();
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;
    assert_eq!(store.loads(), loads + 1, "the open loads it again");
    assert_eq!(ada.text(), "from the server");
}

#[tokio::test]
async fn a_change_of_the_server_that_is_not_an_update_keeps_nothing() {
    let (hub, store, projection) = projected_hub();
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;

    let applied = hub
        .apply(document(7), b"words", DocumentActor::Server)
        .await;

    assert!(matches!(applied, Err(HubError::Document(_))), "{applied:?}");
    assert_eq!(store.kept(document(7)).await, 0);
    assert_eq!(projection.seen(), []);
    assert_eq!(ada.catch_up(), []);
}

#[tokio::test]
async fn a_change_of_the_server_the_projection_fails_for_keeps_nothing() {
    let (hub, store, projection) = projected_hub();
    let update = Client::new(None, 9).typed("from the server");
    projection.fail(true);

    let applied = hub.apply(document(7), &update, DocumentActor::Server).await;

    assert!(
        matches!(applied, Err(HubError::Projection { .. })),
        "{applied:?}"
    );
    assert_eq!(store.kept(document(7)).await, 0);
}

#[tokio::test]
async fn no_message_of_a_client_is_a_change_of_the_server() {
    let (hub, _store, projection) = projected_hub();
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;
    ada.write(&hub, document(7), "hello").await;
    ada.show(&hub, document(7), &json!({ "cursor": 1 })).await;
    ada.close(&hub, document(7)).await;

    let actors: Vec<_> = projection
        .seen()
        .into_iter()
        .map(|seen| seen.actor)
        .collect();
    assert_eq!(actors, ["ada"], "every kind of message is its sender's");
    // And the wire has no message that asks for it.
    let asked = json!({
        "action": "document.apply",
        "data": { "request_id": 1, "document": document(7), "update": "AAA=" },
    });
    assert!(from_value::<ClientMessage>(asked).is_err());
}

#[tokio::test]
async fn a_document_is_projected_again_from_its_store_alone() {
    let (hub, store, projection) = projected_hub();
    let update = Client::new(None, 1).typed("kept words");
    store.append(document(7), &update).await.expect("an append");

    let projected = hub.reproject(document(7)).await;

    assert!(projected.is_ok(), "{projected:?}");
    let seen = Seen {
        text: "kept words".to_owned(),
        actor: "the server",
        at: SystemTime::UNIX_EPOCH,
    };
    assert_eq!(projection.seen(), [seen]);
    assert_eq!(store.kept(document(7)).await, 1, "the log is as it was");
}

#[tokio::test]
async fn a_projection_that_fails_again_is_reported() {
    let (hub, store, projection) = projected_hub();
    let update = Client::new(None, 1).typed("kept words");
    store.append(document(7), &update).await.expect("an append");
    projection.fail(true);

    let projected = hub.reproject(document(7)).await;

    assert!(
        matches!(projected, Err(HubError::Projection { .. })),
        "{projected:?}"
    );
}
