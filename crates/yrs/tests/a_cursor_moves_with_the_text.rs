//! A cursor is a place in a text that follows its character: it is made from an index, travels
//! as bytes, and is found again after others changed the text before it.

use fundamental_core::Identifier as _;
use fundamental_yrs::{DocumentCursor, DocumentId, SharedDocument};
use uuid::Uuid;
use yrs::updates::decoder::Decode;
use yrs::{Doc, GetString, ReadTxn, Text, TextRef, Transact, TransactionMut, Update};

/// A writer's editor, a plain Yjs document, that has caught up with `kept`.
fn editor(writer: u64, kept: &SharedDocument) -> Doc {
    let editor = Doc::with_client_id(writer);
    let all = Update::decode_v1(&kept.snapshot()).expect("a snapshot");
    editor
        .transact_mut()
        .apply_update(all)
        .expect("the snapshot applies");
    editor
}

/// What `editor` sends after `edit` changed its text.
fn edited(editor: &Doc, edit: impl FnOnce(&TextRef, &mut TransactionMut<'_>)) -> Vec<u8> {
    let before = editor.transact().state_vector();
    let body = editor.get_or_insert_text("body");
    edit(&body, &mut editor.transact_mut());
    editor.transact().encode_state_as_update_v1(&before)
}

/// A document in which Ada wrote "hello world".
fn hello_world() -> SharedDocument {
    let mut kept = SharedDocument::new(DocumentId::from_inner(Uuid::from_u128(7)));
    let ada = editor(1, &kept);
    let typed = edited(&ada, |body, txn| body.insert(txn, 0, "hello world"));
    kept.apply_update(&typed).expect("ada's update");
    kept
}

/// The cursor as someone else holds it: sent as bytes and read again.
fn sent(cursor: &DocumentCursor) -> DocumentCursor {
    DocumentCursor::from_bytes(&cursor.to_bytes()).expect("a cursor")
}

fn text(kept: &SharedDocument) -> String {
    let reader = editor(9, kept);
    let body = reader.get_or_insert_text("body");
    body.get_string(&reader.transact())
}

#[test]
fn a_cursor_stays_at_its_character_when_another_client_types_before_it() {
    let mut kept = hello_world();
    let before_w = sent(&kept.cursor("body", 6).expect("a place in the text"));

    let grace = editor(2, &kept);
    let typed = edited(&grace, |body, txn| body.insert(txn, 0, "oh, "));
    kept.apply_update(&typed).expect("grace's update");

    assert_eq!(text(&kept), "oh, hello world");
    assert_eq!(kept.index_of(&before_w), Some(10));
}

#[test]
fn a_cursor_stays_at_its_character_when_text_before_it_is_deleted() {
    let mut kept = hello_world();
    let before_w = sent(&kept.cursor("body", 6).expect("a place in the text"));

    let grace = editor(2, &kept);
    let erased = edited(&grace, |body, txn| body.remove_range(txn, 0, 6));
    kept.apply_update(&erased).expect("grace's update");

    assert_eq!(kept.index_of(&before_w), Some(0));
}

#[test]
fn a_cursor_stays_where_it_is_when_another_client_types_after_it() {
    let mut kept = hello_world();
    let before_w = sent(&kept.cursor("body", 6).expect("a place in the text"));

    let grace = editor(2, &kept);
    let typed = edited(&grace, |body, txn| body.insert(txn, 11, "!"));
    kept.apply_update(&typed).expect("grace's update");

    assert_eq!(kept.index_of(&before_w), Some(6));
}

#[test]
fn a_cursor_at_the_end_stays_at_the_end() {
    let mut kept = hello_world();
    let at_the_end = sent(&kept.cursor("body", 11).expect("the end of the text"));

    let grace = editor(2, &kept);
    let typed = edited(&grace, |body, txn| body.insert(txn, 11, "!"));
    kept.apply_update(&typed).expect("grace's update");

    assert_eq!(kept.index_of(&at_the_end), Some(12));
}

#[test]
fn there_is_no_cursor_past_the_end_of_the_text() {
    assert_eq!(hello_world().cursor("body", 12), None);
}

#[test]
fn there_is_no_cursor_in_a_text_the_document_does_not_have() {
    assert_eq!(hello_world().cursor("title", 0), None);
}

#[test]
fn a_cursor_of_another_document_is_nowhere() {
    let cursor = hello_world().cursor("body", 6).expect("a place");
    let other = SharedDocument::new(DocumentId::from_inner(Uuid::from_u128(8)));

    assert_eq!(other.index_of(&sent(&cursor)), None);
}

#[test]
fn a_copy_that_is_behind_finds_the_cursor_once_it_caught_up() {
    let ahead = hello_world();
    let cursor = sent(&ahead.cursor("body", 6).expect("a place"));
    let mut behind = SharedDocument::new(DocumentId::from_inner(Uuid::from_u128(7)));
    let nowhere_yet = behind.index_of(&cursor);

    let missing = ahead
        .update_since(&behind.state_vector())
        .expect("a state vector");
    behind.apply_update(&missing).expect("what it lacked");

    assert_eq!((nowhere_yet, behind.index_of(&cursor)), (None, Some(6)));
}
