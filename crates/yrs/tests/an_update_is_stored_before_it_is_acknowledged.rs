//! The acknowledgement follows the store: an update is acknowledged once the store has it, and
//! one the store did not keep is refused, reaches nobody and is not in the hub's document.

mod support;

use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use support::{Client, document, hub};

#[tokio::test]
async fn the_acknowledgement_comes_after_the_store_has_the_update() {
    let (hub, store) = hub();
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;
    let before = store.kept(document(7)).await;

    let answer = ada.write(&hub, document(7), "kept words").await;

    let acknowledged = ServerMessage::answer(ada.last_request(), ReplyStatus::Acknowledged);
    assert_eq!(answer, acknowledged);
    assert_eq!((before, store.kept(document(7)).await), (0, 1));
}

#[tokio::test]
async fn a_failed_append_gives_the_sender_an_error_and_no_subscriber_the_update() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;
    store.set_unavailable(true);

    let answer = ada.write(&hub, document(7), "lost words").await;

    let refused = ServerMessage::answer(ada.last_request(), ReplyStatus::Refused);
    assert_eq!(answer, refused);
    assert_eq!(grace.catch_up(), []);
    store.set_unavailable(false);
    assert_eq!(store.kept(document(7)).await, 0);
    // The hub's own document did not take the update either: a later client is given nothing.
    let mut late = Client::new(Some("lin"), 3);
    late.open(&hub, document(7)).await;
    assert_eq!(late.text(), "");
}
