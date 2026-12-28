//! What the client tests share: a `DocumentClient` with an editor of its own and a connection
//! to a real hub, and the pump that moves their messages until both are quiet.

#![allow(dead_code, reason = "shared by test binaries that each use a part")]

use crate::support::{Client, Connection, Hub, text_of};
use fundamental_yrs::DocumentId;
use fundamental_yrs::client::{DocumentClient, DocumentEvent, DocumentEvents, SaveState};
use fundamental_yrs::hub::MemoryConnection;
use fundamental_yrs::wire::{ClientMessage, ServerMessage, ServerPush};
use std::iter::from_fn;
use std::mem::take;
use std::sync::{Arc, Mutex};
use yrs::block::ClientID;
use yrs::updates::decoder::Decode;
use yrs::{Doc, Options, ReadTxn, StateVector, Text, TextRef, Transact, TransactionMut, Update};

/// One person at a `DocumentClient`: a plain Yjs document stands in for the app's editor.
pub struct Desk {
    pub client: DocumentClient,
    events: DocumentEvents,
    editor: Doc,
    /// Whether the editor is a Yjs document with default options, which tidies format marks.
    tidy: bool,
    /// The updates a tidy editor's document produced and the client was not handed yet.
    produced: Arc<Mutex<Vec<Vec<u8>>>>,
    writer: u64,
    principal: &'static str,
    connection: Arc<Connection>,
    /// What the hub sent and the client has not been handed yet, oldest first.
    inbox: Vec<ServerMessage>,
    online: bool,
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
            editor: editor(writer, false),
            tidy: false,
            produced: Arc::default(),
            writer,
            principal,
            connection: Arc::new(MemoryConnection::new(Some(principal), 64)),
            inbox: Vec::new(),
            online: false,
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
        desk.connect();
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

    /// Changes the editor's text as `edit` says and hands the client the change.
    pub fn edits(&mut self, edit: impl FnOnce(&TextRef, &mut TransactionMut<'_>)) {
        let before = self.editor.transact().state_vector();
        let body = self.editor.get_or_insert_text("body");
        edit(&body, &mut self.editor.transact_mut());
        self.changed(&before);
    }

    /// Makes the editor follow the client, as an app does with the events: it applies what
    /// others changed and starts over after a refusal.
    pub fn follows(&mut self) {
        for event in self.events() {
            match event {
                DocumentEvent::Changed { update } => self
                    .editor
                    .transact_mut()
                    .apply_update(Update::decode_v1(&update).expect("an update"))
                    .expect("the update applies"),
                DocumentEvent::Refused { .. } => self.starts_over(),
                _ => {}
            }
        }
        self.hands_over();
    }

    /// Makes the editor a Yjs document with default options, which removes the format marks
    /// it finds needless, also after a change of the others. From here on the desk hands the
    /// client every update the editor's document produces, as the rule of
    /// `DocumentClient::change` says.
    pub fn tidies(&mut self) {
        self.tidy = true;
        self.starts_over();
    }

    /// Hands the client what a tidy editor's document produced since the last time.
    fn hands_over(&mut self) {
        let produced = take(&mut *self.produced.lock().expect("the updates"));
        for update in produced {
            self.client.change(&update).expect("an editor's update");
        }
    }

    /// What the editor shows, as a snapshot.
    pub fn shows(&self) -> Vec<u8> {
        self.editor
            .transact()
            .encode_state_as_update_v1(&StateVector::default())
    }

    fn changed(&mut self, before: &StateVector) {
        if self.tidy {
            return self.hands_over();
        }
        let update = self.editor.transact().encode_state_as_update_v1(before);
        self.client.change(&update).expect("an editor's update");
    }

    /// Puts the editor on the client's local document, as an app does when it opens a
    /// document and after a refusal.
    pub fn starts_over(&mut self) {
        let snapshot = self.client.document().snapshot();
        self.editor = editor(self.writer, self.tidy);
        if self.tidy {
            let produced = self.produced.clone();
            self.editor
                .observe_update_v1("desk", move |_, event| {
                    produced
                        .lock()
                        .expect("the updates")
                        .push(event.update.clone());
                })
                .expect("no transaction is open");
        }
        self.editor
            .transact_mut()
            .apply_update(Update::decode_v1(&snapshot).expect("an update"))
            .expect("the snapshot applies");
        self.hands_over();
    }

    /// Hands the hub the next message the client has to send; whether there was one.
    pub async fn send_one(&mut self, hub: &Hub) -> bool {
        let Some(message) = self.client.outgoing(|| {
            self.requests += 1;
            self.requests
        }) else {
            return false;
        };
        if matches!(message, ClientMessage::Update { .. }) {
            self.updates_sent += 1;
        }
        hub.handle(&self.connection, message).await;
        true
    }

    /// Hands the hub every message the client has to send; whether there was one.
    pub async fn send(&mut self, hub: &Hub) -> bool {
        let mut any = false;
        while self.send_one(hub).await {
            any = true;
        }
        any
    }

    /// How many messages of the hub wait for the client. It takes them off the connection, so
    /// a test that delivers late calls it after each message to the hub, before the
    /// connection's queue is full.
    pub fn waiting(&mut self) -> usize {
        self.inbox.extend(from_fn(|| self.connection.received()));
        self.inbox.len()
    }

    /// Hands the client the waiting message at `at`. With `again` a pushed update stays and
    /// arrives a second time; an answer arrives once, as the client expects of its transport.
    pub fn receive_at(&mut self, at: usize, again: bool) {
        let message = self.inbox.remove(at);
        if again && matches!(message, ServerMessage::Push(ServerPush::Update { .. })) {
            self.inbox.push(message.clone());
        }
        self.client.received(message);
    }

    /// Hands the client every message the hub sent it; whether there was one.
    pub fn receive(&mut self) -> bool {
        let mut any = false;
        while self.waiting() > 0 {
            self.receive_at(0, false);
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

    /// Loses the connection, and with it what the hub sent and the client did not get.
    pub async fn lose(&mut self, hub: &Hub) {
        hub.lost(&self.connection).await;
        self.client.disconnected();
        self.waiting();
        self.inbox.clear();
        self.online = false;
    }

    /// Gets a new connection, as a transport that reconnected.
    pub fn connect(&mut self) {
        self.connection = Arc::new(MemoryConnection::new(Some(self.principal), 64));
        self.client.connected();
        self.online = true;
    }

    pub fn is_online(&self) -> bool {
        self.online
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

/// An editor's Yjs document that writes as `writer`. Unless `tidy`, it leaves the format
/// marks of others alone: yrs would delete the ones it finds needless after each update of
/// the others, and an app has to hand its client those deletions as changes of its own,
/// which only a tidy desk does.
fn editor(writer: u64, tidy: bool) -> Doc {
    Doc::with_options(Options {
        cleanup_formatting: tidy,
        ..Options::with_client_id(ClientID::new(writer))
    })
}

/// The text the hub hands someone who opens `document` now.
pub async fn on_the_hub(hub: &Hub, document: DocumentId) -> String {
    let mut reader = Client::new(Some("reader"), 99);
    reader.open(hub, document).await;
    reader.text()
}
