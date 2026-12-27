//! A hub keeps the clients of a document in step: each receives what the others write, a late
//! one receives what it misses, and nobody receives a document they did not open.

mod support;

use fundamental_yrs::wire::{EncodedBytes, ReplyStatus, ServerMessage};
use support::{Client, document, empty_state_vector, hub, text_of};

/// The update and the state vector an open was answered with.
fn opened(answer: &ServerMessage) -> (Vec<u8>, Vec<u8>) {
    let ServerMessage::Answer {
        status: ReplyStatus::Acknowledged,
        update: Some(update),
        state_vector: Some(state_vector),
        ..
    } = answer
    else {
        panic!("not the answer to an open that was let in: {answer:?}");
    };
    let bytes = |encoded: &EncodedBytes| encoded.decode(1 << 20).expect("base64");
    (bytes(update), bytes(state_vector))
}

fn acknowledged(client: &Client) -> ServerMessage {
    ServerMessage::answer(client.last_request(), ReplyStatus::Acknowledged)
}

fn refused(client: &Client) -> ServerMessage {
    ServerMessage::answer(client.last_request(), ReplyStatus::Refused)
}

fn closed(client: &Client) -> ServerMessage {
    ServerMessage::answer(client.last_request(), ReplyStatus::Closed)
}

/// Writer 5 types "a" in `t`, then a block whose parent is that text block: yrs takes the
/// first block and rejects the update at the second.
const REJECTED: [u8; 17] = [
    1, 2, 5, 0, 0x04, 1, 1, b't', 1, b'a', 0x04, 0, 5, 0, 1, b'b', 0,
];

#[tokio::test]
async fn two_clients_receive_each_others_updates_and_end_equal() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;

    let first = ada.write(&hub, document(7), "ada ").await;
    assert_eq!(first, acknowledged(&ada));
    grace.catch_up();
    let second = grace.write(&hub, document(7), "grace").await;
    assert_eq!(second, acknowledged(&grace));
    ada.catch_up();

    assert_eq!(ada.text(), "ada grace");
    assert_eq!(grace.text(), "ada grace");
    assert_eq!(ada.state_vector(), grace.state_vector());
    assert_eq!(store.kept(document(7)).await, 2);
}

#[tokio::test]
async fn an_open_is_answered_with_the_state_vector_of_the_hubs_document() {
    let (hub, _store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    let first = ada.open(&hub, document(7)).await;
    ada.write(&hub, document(7), "ada ").await;

    let later = grace.open(&hub, document(7)).await;

    assert_eq!(opened(&first).1, empty_state_vector());
    assert_eq!(opened(&later).1, ada.state_vector());
}

#[tokio::test]
async fn a_late_client_receives_the_whole_document_and_a_partial_one_only_what_it_misses() {
    let (hub, _store) = hub();
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;
    let hello = ada.typed("hello ");
    ada.update(&hub, document(7), &hello).await;
    ada.write(&hub, document(7), "world").await;

    let mut late = Client::new(Some("grace"), 2);
    let whole = opened(&late.open(&hub, document(7)).await).0;
    let mut partial = Client::new(Some("lin"), 3);
    partial.apply(&hello);
    let missed = opened(&partial.open(&hub, document(7)).await).0;

    assert_eq!(text_of(&whole), "hello world");
    assert_eq!(late.text(), "hello world");
    assert_eq!(partial.text(), "hello world");
    // What follows "hello " cannot stand without it: on its own it shows nothing.
    assert_eq!(text_of(&missed), "");
    assert!(missed.len() < whole.len(), "{} bytes", missed.len());
}

#[tokio::test]
async fn a_client_receives_no_update_of_a_document_it_did_not_open() {
    let (hub, _store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    let mut lin = Client::new(Some("lin"), 3);
    ada.open(&hub, document(7)).await;
    lin.open(&hub, document(8)).await;
    grace.open(&hub, document(8)).await;

    ada.write(&hub, document(7), "for seven only").await;
    lin.write(&hub, document(8), "for eight").await;

    assert_eq!(grace.catch_up(), [document(8)]);
    assert_eq!(grace.text(), "for eight");
}

#[tokio::test]
async fn a_connection_without_a_principal_is_refused_before_a_load() {
    let (hub, store) = hub();
    let mut anonymous = Client::new(None, 1);

    let answer = anonymous.open(&hub, document(7)).await;

    assert_eq!(answer, closed(&anonymous));
    assert_eq!(store.loads(), 0);
}

#[tokio::test]
async fn an_update_for_an_unopened_document_is_refused() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    grace.open(&hub, document(7)).await;
    let update = ada.typed("unasked");

    // One document is open on the hub, the other was never heard of: the answer is the same.
    let open_elsewhere = ada.update(&hub, document(7), &update).await;
    assert_eq!(open_elsewhere, closed(&ada));
    let unknown = ada.update(&hub, document(8), &update).await;
    assert_eq!(unknown, closed(&ada));

    assert_eq!(grace.catch_up(), []);
    assert_eq!(store.kept(document(7)).await, 0);
    assert_eq!(store.kept(document(8)).await, 0);
}

#[tokio::test]
async fn a_person_the_gate_keeps_out_gets_the_answer_of_an_unopened_document() {
    let (hub, store) = hub();
    let mut stranger = Client::new(Some("stranger"), 1);

    let answer = stranger.open(&hub, document(7)).await;
    assert_eq!(answer, closed(&stranger));
    let update = stranger.write(&hub, document(7), "let me in").await;
    assert_eq!(update, closed(&stranger));

    assert_eq!(store.loads(), 0);
}

#[tokio::test]
async fn a_reader_receives_updates_and_its_own_are_refused() {
    let (hub, store) = hub();
    let (mut ada, mut reader) = (Client::new(Some("ada"), 1), Client::new(Some("reader"), 2));
    ada.open(&hub, document(7)).await;
    reader.open(&hub, document(7)).await;

    ada.write(&hub, document(7), "read this").await;
    assert_eq!(reader.catch_up(), [document(7)]);
    let answer = reader.write(&hub, document(7), " and this").await;

    assert_eq!(answer, refused(&reader));
    assert_eq!(ada.catch_up(), []);
    assert_eq!(store.kept(document(7)).await, 1);
}

#[tokio::test]
async fn an_update_the_gate_refuses_reaches_nobody() {
    let (hub, store) = hub();
    let (mut muted, mut grace) = (Client::new(Some("muted"), 1), Client::new(Some("grace"), 2));
    muted.open(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;

    let answer = muted.write(&hub, document(7), "unheard").await;

    assert_eq!(answer, refused(&muted));
    assert_eq!(grace.catch_up(), []);
    assert_eq!(store.kept(document(7)).await, 0);
    let late = Client::new(Some("lin"), 3).open(&hub, document(7)).await;
    assert_eq!(opened(&late).1, empty_state_vector());
}

#[tokio::test]
async fn bytes_that_are_not_an_update_are_refused_and_the_document_stays_open() {
    let (hub, store) = hub();
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;

    let answer = ada.update(&hub, document(7), &[0xff]).await;
    assert_eq!(answer, refused(&ada));
    let next = ada.write(&hub, document(7), "still here").await;
    assert_eq!(next, acknowledged(&ada));

    assert_eq!(store.kept(document(7)).await, 1);
}

#[tokio::test]
async fn an_update_the_document_rejects_leaves_the_hubs_document_as_it_was() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    ada.write(&hub, document(7), "kept").await;
    grace.open(&hub, document(7)).await;

    let answer = ada.update(&hub, document(7), &REJECTED).await;

    assert_eq!(answer, refused(&ada));
    assert_eq!(grace.catch_up(), []);
    assert_eq!(store.kept(document(7)).await, 1);
    // The part yrs took before it rejected the update, writer 5's block, is not in the hub's
    // document: it holds what ada wrote and nothing else.
    let late = Client::new(Some("lin"), 3).open(&hub, document(7)).await;
    let (whole, state_vector) = opened(&late);
    assert_eq!(state_vector, ada.state_vector());
    assert_eq!(text_of(&whole), "kept");
}

#[tokio::test]
async fn a_state_vector_that_is_not_one_opens_nothing() {
    let (hub, _store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;

    let answer = grace.open_with(&hub, document(7), &[0xff]).await;
    assert_eq!(answer, closed(&grace));
    ada.write(&hub, document(7), "unseen").await;

    assert_eq!(grace.catch_up(), []);
}

#[tokio::test]
async fn a_client_that_closed_a_document_receives_no_more_of_it() {
    let (hub, _store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    grace.open(&hub, document(7)).await;

    let left = grace.close(&hub, document(7)).await;
    assert_eq!(left, acknowledged(&grace));
    ada.write(&hub, document(7), "after grace left").await;
    assert_eq!(grace.catch_up(), []);

    let unopened = grace.write(&hub, document(7), "too late").await;
    assert_eq!(unopened, closed(&grace));
}
