//! A refused change puts the client back on the server's document and is reported to the app.

#![cfg(feature = "client")]

mod client_desk;
mod support;

use client_desk::{Desk, on_the_hub};
use fundamental_yrs::client::{DocumentEvent, SaveState};
use fundamental_yrs::hub::DocumentAccess;
use support::{Client, CountingStore, Hub, NamedGate, document, gated_hub, text_of};

/// Grace wrote "kept " and Muted, who may read and whose updates the gate refuses, typed
/// "draft" after it; the hub has not heard of that yet.
async fn muted_typed() -> (Hub, CountingStore, NamedGate, Desk) {
    let (hub, store, gate) = gated_hub(|builder| builder);
    let mut grace = Client::new(Some("grace"), 2);
    grace.open(&hub, document(7)).await;
    grace.write(&hub, document(7), "kept ").await;
    let mut muted = Desk::opened(&hub, "muted", 1, document(7)).await;
    muted.types("draft");
    muted.events();
    (hub, store, gate, muted)
}

#[tokio::test]
async fn a_refused_change_puts_the_client_back_on_the_servers_document() {
    let (hub, store, _gate, mut muted) = muted_typed().await;
    let typed = muted.text();

    muted.pump(&hub).await;

    assert_eq!(
        (typed, muted.text(), store.kept(document(7)).await),
        ("kept draft".to_owned(), "kept ".to_owned(), 1)
    );
}

#[tokio::test]
async fn a_refused_change_is_reported_to_the_app_with_the_servers_document() {
    let (hub, _store, _gate, mut muted) = muted_typed().await;

    muted.pump(&hub).await;

    let events = muted.events();
    let [
        DocumentEvent::Refused { snapshot },
        DocumentEvent::State(SaveState::Refused),
    ] = events.as_slice()
    else {
        panic!("the refusal is not reported: {events:?}");
    };
    assert_eq!(text_of(snapshot), "kept ");
    assert_eq!(muted.state(), SaveState::Refused);
}

#[tokio::test]
async fn after_a_refusal_the_document_stays_open_and_a_later_change_is_saved() {
    let (hub, _store, gate, mut muted) = muted_typed().await;
    muted.pump(&hub).await;
    muted.starts_over();
    gate.set("muted", DocumentAccess::Write);

    muted.types("again");
    muted.pump(&hub).await;

    assert_eq!(
        (muted.state(), on_the_hub(&hub, document(7)).await),
        (SaveState::AllAcknowledged, "kept again".to_owned())
    );
}
