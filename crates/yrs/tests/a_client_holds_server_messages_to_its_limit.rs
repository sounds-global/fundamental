//! A server message is decoded within the same size limits as a client's; a bad one closes the
//! document and does not panic.

#![cfg(feature = "client")]

mod client_desk;
mod support;

use client_desk::Desk;
use fundamental_yrs::client::{DocumentClient, DocumentEvent};
use fundamental_yrs::wire::{EncodedBytes, ServerMessage, ServerPush};
use std::iter::from_fn;
use support::{Client, document, hub};
use tracing_test::traced_test;

fn update(bytes: &[u8]) -> ServerMessage {
    ServerMessage::Push(ServerPush::Update {
        document: document(7),
        update: EncodedBytes::encode(bytes),
    })
}

/// What a client that takes at most eight bytes tells the app of `message`, and whether it
/// closed.
fn told(message: ServerMessage) -> (bool, Vec<DocumentEvent>) {
    let (client, mut events) = DocumentClient::new(document(7));
    let mut client = client.max_message_bytes(8);
    client.received(message);
    (client.is_closed(), from_fn(|| events.next_now()).collect())
}

#[test]
fn a_server_update_over_the_limit_closes_the_document() {
    let closed = told(update(&[0; 9]));

    assert_eq!(closed, (true, vec![DocumentEvent::Closed]));
}

#[test]
fn server_bytes_that_are_not_an_update_close_the_document() {
    let closed = told(update(b"words"));

    assert_eq!(closed, (true, vec![DocumentEvent::Closed]));
}

#[test]
fn a_server_presence_over_the_limit_closes_the_document() {
    let closed = told(ServerMessage::Push(ServerPush::Presence {
        document: document(7),
        presence: EncodedBytes::encode(&[0; 9]),
    }));

    assert_eq!(closed, (true, vec![DocumentEvent::Closed]));
}

#[test]
fn a_hub_state_vector_over_the_limit_closes_the_document() {
    let (client, _events) = DocumentClient::new(document(7));
    let mut client = client.max_message_bytes(8);
    client.connected();
    let _open = client.outgoing(|| 1);

    client.received(ServerMessage::opened(1, &[0, 0], &[0; 9]));

    assert!(client.is_closed());
}

#[traced_test]
#[test]
fn a_bad_server_message_is_logged_once_without_its_bytes() {
    told(update(b"words"));

    logs_assert(|lines: &[&str]| {
        let warned: Vec<_> = lines
            .iter()
            .filter(|line| line.contains("a server message could not be read"))
            .collect();
        (warned.len() == 1 && warned[0].contains("WARN") && !warned[0].contains("words"))
            .then_some(())
            .ok_or_else(|| format!("{warned:?}"))
    });
}

#[tokio::test]
async fn after_a_bad_server_message_the_client_leaves_the_document_on_the_hub() {
    let (hub, _store) = hub();
    let mut ada = Desk::opened(&hub, "ada", 1, document(7)).await;
    let mut grace = Client::new(Some("grace"), 2);
    grace.open(&hub, document(7)).await;

    ada.client.received(update(b"words"));
    ada.pump(&hub).await;
    grace.write(&hub, document(7), "not for ada").await;

    assert_eq!((ada.receive(), ada.text()), (false, String::new()));
}
