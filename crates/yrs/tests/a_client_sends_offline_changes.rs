//! Changes made while offline are on the server after reconnecting, merged with what others
//! wrote.

#![cfg(feature = "client")]

mod client_desk;
mod support;

use client_desk::{Desk, on_the_hub};
use fundamental_yrs::client::SaveState;
use support::{Client, CountingStore, Hub, document, hub};

/// Ada wrote twice while offline and Grace wrote on the hub meanwhile; Ada is not back yet.
async fn ada_wrote_offline() -> (Hub, CountingStore, Desk, Client) {
    let (hub, store) = hub();
    let mut ada = Desk::opened(&hub, "ada", 1, document(7)).await;
    let mut grace = Client::new(Some("grace"), 2);
    grace.open(&hub, document(7)).await;
    ada.lose(&hub).await;
    ada.types("ada ");
    ada.types("offline ");
    grace.write(&hub, document(7), "grace").await;
    (hub, store, ada, grace)
}

#[tokio::test]
async fn changes_made_offline_are_on_the_server_after_reconnecting_merged_with_what_others_wrote() {
    let (hub, _store, mut ada, mut grace) = ada_wrote_offline().await;

    ada.connect();
    ada.pump(&hub).await;
    grace.catch_up();

    let kept = on_the_hub(&hub, document(7)).await;
    assert!(
        kept.contains("ada offline ") && kept.contains("grace"),
        "{kept}"
    );
    assert_eq!((ada.text(), grace.text()), (kept.clone(), kept));
}

#[tokio::test]
async fn changes_made_offline_go_to_the_server_as_one_update() {
    let (hub, store, mut ada, _grace) = ada_wrote_offline().await;

    ada.connect();
    ada.pump(&hub).await;

    // Grace's update and one of Ada's.
    assert_eq!((ada.updates_sent(), store.kept(document(7)).await), (1, 2));
}

#[tokio::test]
async fn a_client_reads_offline_while_it_is_and_all_acknowledged_once_the_server_has_its_changes() {
    let (hub, _store, mut ada, _grace) = ada_wrote_offline().await;
    let offline = ada.state();

    ada.connect();
    let connected = ada.state();
    ada.pump(&hub).await;

    assert_eq!(
        (offline, connected, ada.state()),
        (
            SaveState::Offline,
            SaveState::Waiting,
            SaveState::AllAcknowledged
        )
    );
}
