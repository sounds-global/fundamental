//! The state reads "all acknowledged" only when the server has every local change.

#![cfg(feature = "client")]

mod client_desk;
mod support;

use client_desk::{Desk, on_the_hub};
use fundamental_yrs::client::SaveState;
use support::{document, hub};

#[tokio::test]
async fn the_state_is_all_acknowledged_only_at_the_steps_where_the_store_has_every_change() {
    let (hub, store) = hub();
    let mut seen = Vec::new();

    let mut ada = Desk::opened(&hub, "ada", 1, document(7)).await;
    seen.push((ada.state(), store.kept(document(7)).await));
    ada.types("hello");
    seen.push((ada.state(), store.kept(document(7)).await));
    ada.send(&hub).await;
    seen.push((ada.state(), store.kept(document(7)).await));
    ada.receive();
    seen.push((ada.state(), store.kept(document(7)).await));

    assert_eq!(
        seen,
        [
            (SaveState::AllAcknowledged, 0),
            (SaveState::Waiting, 0),
            (SaveState::Waiting, 1),
            (SaveState::AllAcknowledged, 1)
        ]
    );
}

#[tokio::test]
async fn a_change_made_while_another_is_in_flight_keeps_the_state_waiting_after_the_first_is_acknowledged()
 {
    let (hub, store) = hub();
    let mut ada = Desk::opened(&hub, "ada", 1, document(7)).await;
    ada.types("one ");
    ada.send(&hub).await;

    ada.types("two");
    ada.receive();

    assert_eq!(
        (
            ada.state(),
            store.kept(document(7)).await,
            on_the_hub(&hub, document(7)).await
        ),
        (SaveState::Waiting, 1, "one ".to_owned())
    );
}

#[tokio::test]
async fn a_change_made_while_another_is_in_flight_is_all_acknowledged_once_the_server_has_both() {
    let (hub, store) = hub();
    let mut ada = Desk::opened(&hub, "ada", 1, document(7)).await;
    ada.types("one ");
    ada.send(&hub).await;
    ada.types("two");

    ada.pump(&hub).await;

    assert_eq!(
        (
            ada.state(),
            store.kept(document(7)).await,
            on_the_hub(&hub, document(7)).await
        ),
        (SaveState::AllAcknowledged, 2, "one two".to_owned())
    );
}

#[tokio::test]
async fn a_change_that_only_deletes_reads_as_waiting_while_the_server_lacks_it() {
    let (hub, _store) = hub();
    let mut ada = Desk::opened(&hub, "ada", 1, document(7)).await;
    ada.types("words");
    ada.pump(&hub).await;

    ada.erases();

    assert_eq!(
        (ada.state(), on_the_hub(&hub, document(7)).await),
        (SaveState::Waiting, "words".to_owned())
    );
}

#[tokio::test]
async fn a_change_that_only_deletes_is_all_acknowledged_once_the_server_has_it() {
    let (hub, _store) = hub();
    let mut ada = Desk::opened(&hub, "ada", 1, document(7)).await;
    ada.types("words");
    ada.pump(&hub).await;
    ada.erases();

    ada.pump(&hub).await;

    assert_eq!(
        (ada.state(), on_the_hub(&hub, document(7)).await),
        (SaveState::AllAcknowledged, String::new())
    );
}
