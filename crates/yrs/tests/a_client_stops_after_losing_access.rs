//! After losing access the client stops reconnecting to that document and reports it.

#![cfg(feature = "client")]

mod client_desk;
mod support;

use client_desk::Desk;
use fundamental_yrs::client::{DocumentEvent, SaveState};
use fundamental_yrs::hub::DocumentAccess;
use support::{Hub, document, gated_hub};

/// Ada had document 7 open when her access was taken away; her client has not heard yet.
async fn ada_lost_access() -> (Hub, Desk) {
    let (hub, _store, gate) = gated_hub(|builder| builder);
    let mut ada = Desk::opened(&hub, "ada", 1, document(7)).await;
    ada.events();
    gate.set("ada", DocumentAccess::No);
    hub.recheck(document(7)).await;
    (hub, ada)
}

#[tokio::test]
async fn after_losing_access_the_client_reports_that_the_document_was_closed() {
    let (hub, mut ada) = ada_lost_access().await;

    ada.pump(&hub).await;

    assert_eq!(
        (ada.client.is_closed(), ada.events()),
        (true, vec![DocumentEvent::Closed])
    );
}

#[tokio::test]
async fn after_losing_access_the_client_stops_reconnecting_to_the_document() {
    let (hub, mut ada) = ada_lost_access().await;
    ada.pump(&hub).await;
    ada.lose(&hub).await;

    ada.connect();

    assert_eq!(ada.client.outgoing(|| 99), None);
}

#[tokio::test]
async fn a_change_that_was_not_saved_when_access_was_lost_reads_as_refused() {
    let (hub, mut ada) = ada_lost_access().await;

    ada.types("late");
    ada.pump(&hub).await;

    assert_eq!(
        (ada.client.is_closed(), ada.state()),
        (true, SaveState::Refused)
    );
}

#[tokio::test]
async fn a_document_the_gate_never_lets_a_person_into_is_closed_at_its_open() {
    let (hub, _store, _gate) = gated_hub(|builder| builder);

    let mut stranger = Desk::opened(&hub, "stranger", 1, document(7)).await;

    assert_eq!(
        (stranger.client.is_closed(), stranger.events()),
        (true, vec![DocumentEvent::Closed])
    );
}
