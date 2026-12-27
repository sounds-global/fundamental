//! Two hubs on one store and one bus: what a client of one writes reaches the clients of the
//! other, and comes back to nobody on the hub it was written on.

mod support;

use support::{Client, document, two_hubs};

#[tokio::test]
async fn two_hubs_on_one_store_and_one_bus_keep_their_clients_equal() {
    let (first, second, store) = two_hubs();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&first, document(7)).await;
    grace.open(&second, document(7)).await;

    ada.write(&first, document(7), "ada ").await;
    assert!(second.relay().await);
    grace.catch_up();
    grace.write(&second, document(7), "grace").await;
    assert!(first.relay().await);
    // Had ada's own update come back to her hub, it would be what she is sent here.
    assert_eq!(ada.catch_up(), [document(7)]);

    assert_eq!(ada.text(), "ada grace");
    assert_eq!(grace.text(), "ada grace");
    assert_eq!(ada.state_vector(), grace.state_vector());
    assert_eq!(store.kept(document(7)).await, 2);
}

#[tokio::test]
async fn an_update_the_bus_brings_while_a_document_loads_reaches_it() {
    let (first, second, store) = two_hubs();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&first, document(7)).await;
    let load = store.hold_loads().await;

    // Grace's open is polled first: its load has read the log when ada's update is appended.
    tokio::join!(grace.open(&second, document(7)), async {
        ada.write(&first, document(7), "after the load read").await;
        drop(load);
        assert!(second.relay().await);
    });
    grace.catch_up();

    assert_eq!(grace.text(), "after the load read");
    assert_eq!(ada.state_vector(), grace.state_vector());
}

#[tokio::test]
async fn an_update_from_the_bus_is_not_appended_to_the_store_again() {
    let (first, second, store) = two_hubs();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&first, document(7)).await;
    grace.open(&second, document(7)).await;

    ada.write(&first, document(7), "once").await;
    second.relay().await;

    assert_eq!(store.kept(document(7)).await, 1);
}

#[tokio::test]
async fn a_client_that_opens_on_the_other_hub_later_is_given_what_the_bus_brought() {
    let (first, second, _store) = two_hubs();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&first, document(7)).await;
    grace.open(&second, document(7)).await;
    ada.write(&first, document(7), "from the first hub").await;
    second.relay().await;

    let mut late = Client::new(Some("lin"), 3);
    late.open(&second, document(7)).await;

    assert_eq!(late.text(), "from the first hub");
}

#[tokio::test]
async fn an_update_of_a_document_nobody_has_open_on_the_other_hub_is_passed_over() {
    let (first, second, store) = two_hubs();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&first, document(7)).await;
    grace.open(&second, document(8)).await;

    ada.write(&first, document(7), "for seven only").await;
    let relayed = second.relay().await;

    assert!(relayed);
    assert_eq!(grace.catch_up(), []);
    // The second hub did not load the document to pass the update over.
    assert_eq!(store.loads(), 2);
}
