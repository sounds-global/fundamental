//! The hub shows the app's projection the document after each accepted update, in the unit
//! of work that appends the update.

mod support;

use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use std::time::SystemTime;
use support::{Client, document, projected_hub};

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
