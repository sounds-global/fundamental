//! What the hub tests share: a hub on a store that counts its loads and fails when told to, a
//! gate that knows a few names, and a client with an editor of its own.

#![allow(dead_code, reason = "shared by test binaries that each use a part")]

use fundamental_core::{AnyError, Identifier as _};
use fundamental_yrs::hub::{
    DocumentAccess, DocumentGate, DocumentHub, DocumentHubBuilder, HandSetClock, MemoryConnection,
};
use fundamental_yrs::wire::{ClientMessage, EncodedBytes, ServerMessage, ServerPush};
use fundamental_yrs::{
    DocumentId, DocumentStore, MemoryDocumentStore, SharedDocument, StoreError, StoredDocument,
};
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use uuid::Uuid;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, GetString, ReadTxn, StateVector, Text, Transact, Update};

/// The most bytes a test message holds.
const LIMIT: usize = 1 << 20;

pub type Connection = MemoryConnection<&'static str>;
pub type Hub = DocumentHub<CountingStore, NamedGate, HandSetClock, Connection>;

pub fn document(number: u128) -> DocumentId {
    DocumentId::from_inner(Uuid::from_u128(number))
}

/// A hub, and the store it keeps documents in.
pub fn hub() -> (Hub, CountingStore) {
    hub_with_limit(LIMIT)
}

/// A hub that takes updates and state vectors of at most `bytes`, and its store.
pub fn hub_with_limit(bytes: usize) -> (Hub, CountingStore) {
    let store = CountingStore::default();
    let hub = DocumentHubBuilder::new(store.clone(), NamedGate, HandSetClock::new())
        .max_message_bytes(bytes)
        .build();
    (hub, store)
}

/// What a store or a gate that is told to fail says.
fn out_of_reach() -> AnyError {
    AnyError::new(StoreError::SnapshotAhead { up_to: 1, last: 0 })
}

/// A memory store that counts how often a document was loaded from it.
#[derive(Clone, Default)]
pub struct CountingStore {
    inner: MemoryDocumentStore,
    loads: Arc<AtomicUsize>,
    loads_fail: Arc<AtomicBool>,
    appends_fail: Arc<AtomicBool>,
}

impl CountingStore {
    /// From now on every load fails.
    pub fn fail_loads(&self) {
        self.loads_fail.store(true, Ordering::SeqCst);
    }

    /// From now on every append fails.
    pub fn fail_appends(&self) {
        self.appends_fail.store(true, Ordering::SeqCst);
    }

    pub fn loads(&self) -> usize {
        self.loads.load(Ordering::SeqCst)
    }

    /// How many updates the store holds of `document`.
    pub async fn kept(&self, document: DocumentId) -> u64 {
        self.inner.load(document).await.expect("a load").sequence()
    }
}

impl DocumentStore for CountingStore {
    async fn append(&self, document: DocumentId, update: &[u8]) -> Result<u64, StoreError> {
        if self.appends_fail.load(Ordering::SeqCst) {
            return Err(StoreError::Unavailable {
                cause: out_of_reach(),
            });
        }
        self.inner.append(document, update).await
    }

    async fn load(&self, document: DocumentId) -> Result<StoredDocument, StoreError> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        if self.loads_fail.load(Ordering::SeqCst) {
            return Err(StoreError::Unavailable {
                cause: out_of_reach(),
            });
        }
        self.inner.load(document).await
    }

    async fn put_snapshot(
        &self,
        document: DocumentId,
        up_to: u64,
        snapshot: &[u8],
    ) -> Result<(), StoreError> {
        self.inner.put_snapshot(document, up_to, snapshot).await
    }
}

/// Keeps `stranger` out, lets `reader` read, and lets everyone else write; nothing `muted`
/// writes gets through. It fails when `unknown` opens and when `unchecked` writes.
pub struct NamedGate;

impl DocumentGate for NamedGate {
    type Principal = &'static str;

    async fn open(
        &self,
        principal: &&'static str,
        _document: DocumentId,
    ) -> Result<DocumentAccess, AnyError> {
        Ok(match *principal {
            "unknown" => return Err(out_of_reach()),
            "stranger" => DocumentAccess::No,
            "reader" => DocumentAccess::Read,
            _ => DocumentAccess::Write,
        })
    }

    async fn update(
        &self,
        principal: &&'static str,
        _document: DocumentId,
        _before: &SharedDocument,
        _after: &SharedDocument,
    ) -> Result<bool, AnyError> {
        if *principal == "unchecked" {
            return Err(out_of_reach());
        }
        Ok(*principal != "muted")
    }
}

/// One person: an editor, which is a plain Yjs document as a browser holds one, and a
/// connection to a hub.
pub struct Client {
    editor: Doc,
    connection: Arc<Connection>,
    requests: u64,
}

impl Client {
    /// A client of `principal` (`None` for one that has not signed in) whose editor writes as
    /// `writer`.
    pub fn new(principal: Option<&'static str>, writer: u64) -> Self {
        Self {
            editor: Doc::with_client_id(writer),
            connection: Arc::new(MemoryConnection::new(principal, 64)),
            requests: 0,
        }
    }

    /// Opens `document` with what the editor holds and applies what the hub answers.
    pub async fn open(&mut self, hub: &Hub, document: DocumentId) -> ServerMessage {
        let state_vector = self.state_vector();
        self.open_with(hub, document, &state_vector).await
    }

    /// Opens `document` with `state_vector` as what the editor holds.
    pub async fn open_with(
        &mut self,
        hub: &Hub,
        document: DocumentId,
        state_vector: &[u8],
    ) -> ServerMessage {
        let state_vector = EncodedBytes::encode(state_vector);
        let answer = self
            .ask(hub, |request_id| ClientMessage::Open {
                request_id,
                document,
                state_vector,
            })
            .await;
        if let ServerMessage::Answer {
            update: Some(update),
            ..
        } = &answer
        {
            self.apply(&update.decode(LIMIT).expect("base64"));
        }
        answer
    }

    /// Types `words` at the end of the editor's text and returns the update it makes.
    pub fn typed(&self, words: &str) -> Vec<u8> {
        let before = self.editor.transact().state_vector();
        let body = self.editor.get_or_insert_text("body");
        {
            let mut txn = self.editor.transact_mut();
            let end = body.len(&txn);
            body.insert(&mut txn, end, words);
        }
        self.editor.transact().encode_state_as_update_v1(&before)
    }

    /// Sends `update` for `document` and returns the hub's answer.
    pub async fn update(
        &mut self,
        hub: &Hub,
        document: DocumentId,
        update: &[u8],
    ) -> ServerMessage {
        let update = EncodedBytes::encode(update);
        self.ask(hub, |request_id| ClientMessage::Update {
            request_id,
            document,
            update,
        })
        .await
    }

    /// Types `words` and sends them.
    pub async fn write(&mut self, hub: &Hub, document: DocumentId, words: &str) -> ServerMessage {
        let update = self.typed(words);
        self.update(hub, document, &update).await
    }

    /// Leaves `document`.
    pub async fn close(&mut self, hub: &Hub, document: DocumentId) -> ServerMessage {
        self.ask(hub, |request_id| ClientMessage::Close {
            request_id,
            document,
        })
        .await
    }

    /// Applies every update of others that waits on the connection, and says which documents
    /// they were for.
    pub fn catch_up(&mut self) -> Vec<DocumentId> {
        let mut documents = Vec::new();
        while let Some(message) = self.connection.received() {
            match message {
                ServerMessage::Push(ServerPush::Update { document, update }) => {
                    self.apply(&update.decode(LIMIT).expect("base64"));
                    documents.push(document);
                }
                other => panic!("an answer nobody asked for: {other:?}"),
            }
        }
        documents
    }

    /// Applies an update to the editor, as if it had been received.
    pub fn apply(&self, update: &[u8]) {
        let update = Update::decode_v1(update).expect("an update");
        self.editor
            .transact_mut()
            .apply_update(update)
            .expect("the update applies");
    }

    /// The number the client gave its last request.
    pub fn last_request(&self) -> u64 {
        self.requests
    }

    pub fn text(&self) -> String {
        self.editor
            .get_or_insert_text("body")
            .get_string(&self.editor.transact())
    }

    pub fn state_vector(&self) -> Vec<u8> {
        self.editor.transact().state_vector().encode_v1()
    }

    /// Sends the message `request` makes of the next request number, applies the updates of
    /// others that arrive before the answer, and returns the answer.
    async fn ask(
        &mut self,
        hub: &Hub,
        request: impl FnOnce(u64) -> ClientMessage,
    ) -> ServerMessage {
        self.requests += 1;
        on_a_task(hub.handle(&self.connection, request(self.requests))).await;
        loop {
            match self.connection.received().expect("an answer") {
                ServerMessage::Push(ServerPush::Update { update, .. }) => {
                    self.apply(&update.decode(LIMIT).expect("base64"));
                }
                answer => return answer,
            }
        }
    }
}

/// The text a reader sees who applies `update` to an empty Yjs document.
pub fn text_of(update: &[u8]) -> String {
    let reader = Doc::new();
    let update = Update::decode_v1(update).expect("an update");
    reader
        .transact_mut()
        .apply_update(update)
        .expect("the update applies");
    reader
        .get_or_insert_text("body")
        .get_string(&reader.transact())
}

/// The state vector of a document nobody wrote in.
pub fn empty_state_vector() -> Vec<u8> {
    StateVector::default().encode_v1()
}

/// A hub is asked on a task of the connection, so what it answers with must be `Send`.
fn on_a_task<T>(asked: impl Future<Output = T> + Send) -> impl Future<Output = T> {
    asked
}
