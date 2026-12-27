//! The cursor messages of one connection are joined: the others are sent at most one in 50
//! milliseconds of the hub's clock, and the last one always arrives.

mod support;

use serde_json::{Value, json};
use std::time::Duration;
use support::{Client, Hub, Shown, document, timed_hub};

/// One push that shows Ada (Yjs client 1) with her cursor at `cursor`.
fn ada_at(cursor: u32) -> Shown {
    let user = json!({ "id": "id-of-ada", "name": "ada", "color": "colour-of-ada" });
    vec![(1, json!({ "cursor": cursor, "user": user }))]
}

fn cursor(at: u32) -> Value {
    json!({ "cursor": at })
}

async fn ada_and_grace(hub: &Hub) -> (Client, Client) {
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(hub, document(7)).await;
    grace.open(hub, document(7)).await;
    (ada, grace)
}

#[tokio::test]
async fn subscribers_get_at_most_one_cursor_per_fifty_milliseconds_and_always_the_last() {
    let (hub, _store, clock) = timed_hub();
    let (mut ada, mut grace) = ada_and_grace(&hub).await;

    for at in [1, 2, 3] {
        ada.show(&hub, document(7), &cursor(at)).await;
    }
    let at_once = grace.presences();
    clock.advance(Duration::from_millis(49));
    hub.tick().await;
    let too_soon = grace.presences();
    clock.advance(Duration::from_millis(1));
    hub.tick().await;
    let when_due = grace.presences();
    clock.advance(Duration::from_millis(50));
    hub.tick().await;
    let after = grace.presences();

    assert_eq!(
        (at_once, too_soon, when_due, after),
        (vec![ada_at(1)], vec![], vec![ada_at(3)], vec![])
    );
}

#[tokio::test]
async fn a_cursor_fifty_milliseconds_after_the_last_is_sent_at_once() {
    let (hub, _store, clock) = timed_hub();
    let (mut ada, mut grace) = ada_and_grace(&hub).await;

    ada.show(&hub, document(7), &cursor(1)).await;
    clock.advance(Duration::from_millis(50));
    ada.show(&hub, document(7), &cursor(2)).await;

    assert_eq!(grace.presences(), [ada_at(1), ada_at(2)]);
}
