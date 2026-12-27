//! A subscriber that does not read holds up nobody: when its queue is full the hub ends its
//! connection, the others are sent what was written, and it connects and opens again.

mod support;

use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use support::{Client, document, hub};

/// Ada wrote "one " and "two" while `slow`, whose queue holds one message, read nothing.
struct Stalled {
    hub: support::Hub,
    ada: Client,
    grace: Client,
    slow: Client,
    answers: [ServerMessage; 2],
}

async fn stalled() -> Stalled {
    let (hub, _store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    let mut slow = Client::with_queue(Some("lin"), 3, 1);
    for client in [&mut ada, &mut grace, &mut slow] {
        client.open(&hub, document(7)).await;
    }
    let answers = [
        ada.write(&hub, document(7), "one ").await,
        ada.write(&hub, document(7), "two").await,
    ];
    Stalled {
        hub,
        ada,
        grace,
        slow,
        answers,
    }
}

#[tokio::test]
async fn a_subscriber_with_a_full_queue_is_disconnected_and_can_open_again() {
    let mut stalled = stalled().await;
    let connected_before = stalled.slow.is_connected();

    stalled.slow.reconnect(&stalled.hub).await;
    let opened = stalled.slow.open(&stalled.hub, document(7)).await;

    assert!(!connected_before);
    assert!(matches!(
        opened,
        ServerMessage::Answer {
            status: ReplyStatus::Acknowledged,
            ..
        }
    ));
    assert_eq!(stalled.slow.text(), "one two");
}

#[tokio::test]
async fn a_full_queue_holds_up_neither_the_writer_nor_the_other_subscribers() {
    let mut stalled = stalled().await;

    let acknowledged = |request_id| ServerMessage::answer(request_id, ReplyStatus::Acknowledged);
    let last = stalled.ada.last_request();
    assert_eq!(
        stalled.answers,
        [acknowledged(last - 1), acknowledged(last)]
    );
    assert_eq!(stalled.grace.catch_up(), [document(7), document(7)]);
    assert_eq!(stalled.grace.text(), "one two");
}

#[tokio::test]
async fn a_subscriber_that_was_disconnected_is_sent_nothing_more() {
    let mut stalled = stalled().await;
    let lost = stalled.slow.reconnect(&stalled.hub).await;
    // What waited when the queue filled up can still be read; nothing follows it.
    let waiting = lost.received();

    stalled.ada.write(&stalled.hub, document(7), " three").await;

    assert!(matches!(waiting, Some(ServerMessage::Push(_))));
    assert_eq!(lost.received(), None);
}
