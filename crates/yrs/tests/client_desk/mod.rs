//! What the client tests share: a `DocumentClient` with an editor of its own and a connection
//! to a real hub, and the pump that moves their messages until both are quiet.

#![allow(dead_code, reason = "shared by test binaries that each use a part")]

use crate::support::{Client, Connection, Hub, text_of};
use fundamental_yrs::DocumentId;
use fundamental_yrs::client::{DocumentClient, DocumentEvent, DocumentEvents, SaveState};
use fundamental_yrs::hub::MemoryConnection;
use fundamental_yrs::wire::ClientMessage;
use std::iter::from_fn;
use std::sync::Arc;
use yrs::updates::decoder::Decode;
use yrs::{Doc, ReadTxn, StateVector, Text, Transact, Update};

/// One person at a `DocumentClient`: a plain Yjs document stands in for the app's editor.
pub struct Desk {
    pub client: DocumentClient,
    events: DocumentEvents,
    editor: Doc,
    writer: u64,
    principal: &'static str,
    connection: Arc<Connection>,
    requests: u64,
    updates_sent: usize,
}

impl Desk {
    /// A desk of `principal` whose editor writes as `writer`, offline.
    pub fn new(principal: &'static str, writer: u64, document: DocumentId) -> Self {
        let (client, events) = DocumentClient::new(document);
        Self {
            client,
            events,
            editor: Doc::with_client_id(writer),
            writer,
            principal,
            connection: Arc::new(MemoryConnection::new(Some(principal), 64)),
            requests: 0,
            updates_sent: 0,
        }
    }

    /// A desk with `document` open on `hub`, its editor holding what the hub had.
    pub async fn opened(
        hub: &Hub,
        principal: &'static str,
        writer: u64,
        document: DocumentId,
    ) -> Self {
        let mut desk = Self::new(principal, writer, document);
        desk.client.connected();
        desk.pump(hub).await;
        desk.starts_over();
        desk
    }

    /// Types `words` at the end of the editor's text and hands the client the change.
    pub fn types(&mut self, words: &str) {
        let before = self.editor.transact().state_vector();
        let body = self.editor.get_or_insert_text("body");
        let end = body.len(&self.editor.transact());
        body.insert(&mut self.editor.transact_mut(), end, words);
        self.changed(&before);
    }

    /// Deletes all of the editor's text and hands the client the change.
    pub fn erases(&mut self) {
        let before = self.editor.transact().state_vector();
        let body = self.editor.get_or_insert_text("body");
        let end = body.len(&self.editor.transact());
        body.remove_range(&mut self.editor.transact_mut(), 0, end);
        self.changed(&before);
    }

    fn changed(&mut self, before: &StateVector) {
        let update = self.editor.transact().encode_state_as_update_v1(before);
        self.client.change(&update).expect("an editor's update");
    }

    /// Puts the editor on the client's local document, as an app does when it opens a
    /// document and after a refusal.
    pub fn starts_over(&mut self) {
        let snapshot = self.client.document().snapshot();
        self.editor = Doc::with_client_id(self.writer);
        self.editor
            .transact_mut()
            .apply_update(Update::decode_v1(&snapshot).expect("an update"))
            .expect("the snapshot applies");
    }

    /// Hands the hub every message the client has to send; whether there was one.
    pub async fn send(&mut self, hub: &Hub) -> bool {
        let mut any = false;
        while let Some(message) = self.client.outgoing(|| {
            self.requests += 1;
            self.requests
        }) {
            if matches!(message, ClientMessage::Update { .. }) {
                self.updates_sent += 1;
            }
            hub.handle(&self.connection, message).await;
            any = true;
        }
        any
    }

    /// Hands the client every message the hub sent it; whether there was one.
    pub fn receive(&mut self) -> bool {
        let mut any = false;
        while let Some(message) = self.connection.received() {
            self.client.received(message);
            any = true;
        }
        any
    }

    /// Moves messages both ways until the client and the hub are quiet.
    pub async fn pump(&mut self, hub: &Hub) {
        loop {
            let sent = self.send(hub).await;
            let received = self.receive();
            if !sent && !received {
                return;
            }
        }
    }

    /// Loses the connection.
    pub async fn lose(&mut self, hub: &Hub) {
        hub.lost(&self.connection).await;
        self.client.disconnected();
    }

    /// Gets a new connection, as a transport that reconnected.
    pub fn connect(&mut self) {
        self.connection = Arc::new(MemoryConnection::new(Some(self.principal), 64));
        self.client.connected();
    }

    pub fn text(&self) -> String {
        text_of(&self.client.document().snapshot())
    }

    pub fn state(&self) -> SaveState {
        self.client.state()
    }

    /// The events the app has not read yet, oldest first.
    pub fn events(&mut self) -> Vec<DocumentEvent> {
        from_fn(|| self.events.next_now()).collect()
    }

    /// How many updates the client sent the hub.
    pub fn updates_sent(&self) -> usize {
        self.updates_sent
    }
}

/// The text the hub hands someone who opens `document` now.
pub async fn on_the_hub(hub: &Hub, document: DocumentId) -> String {
    let mut reader = Client::new(Some("reader"), 99);
    reader.open(hub, document).await;
    reader.text()
}
