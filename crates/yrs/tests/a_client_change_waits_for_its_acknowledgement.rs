//! A local change is visible at once and reads as waiting until the server acknowledged it.

#![cfg(feature = "client")]

mod client_desk;
mod support;

use client_desk::{Desk, on_the_hub};
use fundamental_yrs::client::SaveState;
use support::{document, hub};

#[tokio::test]
async fn a_local_change_is_visible_at_once_and_reads_as_waiting() {
    let (hub, store) = hub();
    let mut ada = Desk::opened(&hub, "ada", 1, document(7)).await;

    ada.types("hello");

    assert_eq!(
        (ada.text(), ada.state(), store.kept(document(7)).await),
        ("hello".to_owned(), SaveState::Waiting, 0)
    );
}

#[tokio::test]
async fn a_local_change_reads_as_waiting_until_the_server_acknowledged_it() {
    let (hub, store) = hub();
    let mut ada = Desk::opened(&hub, "ada", 1, document(7)).await;
    ada.types("hello");

    ada.send(&hub).await;
    let sent = (ada.state(), store.kept(document(7)).await);
    ada.receive();

    assert_eq!(
        (sent, ada.state(), on_the_hub(&hub, document(7)).await),
        (
            (SaveState::Waiting, 1),
            SaveState::AllAcknowledged,
            "hello".to_owned()
        )
    );
}
