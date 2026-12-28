//! What the hub tests share: a hub on a store that counts its loads and fails when told to, a
//! gate that knows a few names and remembers what it was asked, identities by name, a
//! projection that remembers what it was shown, and a client with an editor of its own.

#![allow(dead_code, reason = "shared by test binaries that each use a part")]

use fundamental_core::{AnyError, AuthenticatedPrincipal, Identifier as _};
use fundamental_yrs::hub::{
    DocumentAccess, DocumentActor, DocumentConnection as _, DocumentGate, DocumentHub,
    DocumentHubBuilder, DocumentIdentities, DocumentProjection, HandSetClock, LocalDocumentBus,
    MemoryConnection, PresenceIdentity,
};
use fundamental_yrs::wire::{ClientMessage, EncodedBytes, ServerMessage, ServerPush};
use fundamental_yrs::{
    DocumentId, DocumentStore, MemoryDocumentStore, MemoryUnitOfWork, SharedDocument, StoreError,
    StoredDocument,
};
use serde_json::{Value, from_str};
use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as Guarded, PoisonError};
use std::time::SystemTime;
use tokio::sync::{Mutex, OwnedMutexGuard};
use uuid::Uuid;
use yrs::block::ClientID;
use yrs::sync::awareness::{AwarenessUpdate, AwarenessUpdateEntry};
use yrs::types::text::YChange;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, GetString, ReadTxn, StateVector, Text, Transact, Update};

/// The most bytes a test message holds.
const LIMIT: usize = 1 << 20;

pub type Connection = MemoryConnection<&'static str>;
pub type Hub = DocumentHub<
    CountingStore,
    NamedGate,
    HandSetClock,
    Connection,
    LocalDocumentBus,
    NamedIdentities,
    SeenProjection,
>;
pub type HubBuilder = DocumentHubBuilder<
    CountingStore,
    NamedGate,
    HandSetClock,
    LocalDocumentBus,
    NamedIdentities,
    SeenProjection,
>;

/// The states of one presence push: each Yjs client with what it shows, lowest client first.
pub type Shown = Vec<(u64, Value)>;

pub fn document(number: u128) -> DocumentId {
    DocumentId::from_inner(Uuid::from_u128(number))
}

/// A hub, and the store it keeps documents in.
pub fn hub() -> (Hub, CountingStore) {
    hub_with_limit(LIMIT)
}

/// A hub that takes updates and state vectors of at most `bytes`, and its store.
pub fn hub_with_limit(bytes: usize) -> (Hub, CountingStore) {
    hub_built(|builder| builder.max_message_bytes(bytes))
}

/// A hub whose builder `bounds` had a say in, and its store.
pub fn hub_built(bounds: impl FnOnce(HubBuilder) -> HubBuilder) -> (Hub, CountingStore) {
    let (hub, store, _gate) = gated_hub(bounds);
    (hub, store)
}

/// A hub whose builder `bounds` had a say in, its store and its gate.
pub fn gated_hub(bounds: impl FnOnce(HubBuilder) -> HubBuilder) -> (Hub, CountingStore, NamedGate) {
    let (store, gate) = (CountingStore::default(), NamedGate::default());
    let builder = DocumentHubBuilder::new(store.clone(), gate.clone(), HandSetClock::new())
        .identities(NamedIdentities)
        .projection(SeenProjection::default());
    (bounds(builder).build(), store, gate)
}

/// A hub with the projection it shows every accepted update to.
pub fn projected_hub() -> (Hub, CountingStore, SeenProjection) {
    let projection = SeenProjection::default();
    let (hub, store) = hub_built(|builder| builder.projection(projection.clone()));
    (hub, store, projection)
}

/// A hub, its store and the clock it reads.
pub fn timed_hub() -> (Hub, CountingStore, HandSetClock) {
    let (store, clock) = (CountingStore::default(), HandSetClock::new());
    let hub = DocumentHubBuilder::new(store.clone(), NamedGate::default(), clock.clone())
        .identities(NamedIdentities)
        .projection(SeenProjection::default())
        .build();
    (hub, store, clock)
}

/// Two hubs on one store and one bus, and that store.
pub fn two_hubs() -> (Hub, Hub, CountingStore) {
    let store = CountingStore::default();
    let bus = LocalDocumentBus::new();
    let hub = |bus| {
        DocumentHubBuilder::new(store.clone(), NamedGate::default(), HandSetClock::new())
            .bus(bus)
            .identities(NamedIdentities)
            .projection(SeenProjection::default())
            .build()
    };
    let (first, second) = (hub(bus.join()), hub(bus));
    (first, second, store)
}

/// What a store or a gate that is told to fail says.
fn out_of_reach() -> AnyError {
    AnyError::new(StoreError::SnapshotAhead { up_to: 1, last: 0 })
}

/// What a [`SeenProjection`] was shown of one update: the document's text, who the hub said
/// made the change, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub text: String,
    pub actor: &'static str,
    pub at: SystemTime,
}

/// A projection that remembers what it was shown, and fails without remembering it after
/// `fail(true)`.
#[derive(Clone, Default)]
pub struct SeenProjection {
    seen: Arc<Guarded<Vec<Seen>>>,
    failing: Arc<AtomicBool>,
}

impl SeenProjection {
    pub fn fail(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    /// What it was shown, oldest first.
    pub fn seen(&self) -> Vec<Seen> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl DocumentProjection<MemoryUnitOfWork, &'static str> for SeenProjection {
    async fn project(
        &self,
        _work: &mut MemoryUnitOfWork,
        document: &SharedDocument,
        actor: DocumentActor<'_, &'static str>,
        at: SystemTime,
    ) -> Result<(), AnyError> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(out_of_reach());
        }
        let actor = match actor {
            DocumentActor::Principal(actor) => actor,
            DocumentActor::Server => "the server",
            other => panic!("an actor the tests do not know: {other:?}"),
        };
        let text = text_of(&document.snapshot());
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Seen { text, actor, at });
        Ok(())
    }
}

/// A memory store that counts how often a document was loaded from it.
#[derive(Clone, Default)]
pub struct CountingStore {
    inner: MemoryDocumentStore,
    loads: Arc<AtomicUsize>,
    held: Arc<Mutex<()>>,
    held_loads: Arc<Mutex<()>>,
    held_snapshots: Arc<Mutex<()>>,
}

impl CountingStore {
    /// Whether every call fails from now on; `kept` reads a store that is available.
    pub fn set_unavailable(&self, unavailable: bool) {
        self.inner.set_unavailable(unavailable);
    }

    /// Until what it answers is dropped, a commit keeps the update and then does not return.
    pub async fn hold(&self) -> OwnedMutexGuard<()> {
        Arc::clone(&self.held).lock_owned().await
    }

    /// Until what it answers is dropped, a load reads the document and then does not return.
    pub async fn hold_loads(&self) -> OwnedMutexGuard<()> {
        Arc::clone(&self.held_loads).lock_owned().await
    }

    /// Until what it answers is dropped, a snapshot is kept and then `put_snapshot` does not
    /// return: a compaction stands between its snapshot and its trim.
    pub async fn hold_snapshots(&self) -> OwnedMutexGuard<()> {
        Arc::clone(&self.held_snapshots).lock_owned().await
    }

    /// What the store holds of `document`.
    pub async fn stored(&self, document: DocumentId) -> StoredDocument {
        self.inner.load(document).await.expect("a load")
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
    type UnitOfWork = MemoryUnitOfWork;

    async fn begin(&self) -> Result<MemoryUnitOfWork, StoreError> {
        self.inner.begin().await
    }

    async fn append_in(
        &self,
        work: &mut MemoryUnitOfWork,
        document: DocumentId,
        update: &[u8],
    ) -> Result<u64, StoreError> {
        self.inner.append_in(work, document, update).await
    }

    async fn commit(&self, work: MemoryUnitOfWork) -> Result<(), StoreError> {
        self.inner.commit(work).await?;
        drop(self.held.lock().await);
        Ok(())
    }

    async fn load(&self, document: DocumentId) -> Result<StoredDocument, StoreError> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        let stored = self.inner.load(document).await?;
        drop(self.held_loads.lock().await);
        Ok(stored)
    }

    async fn put_snapshot(
        &self,
        document: DocumentId,
        up_to: u64,
        snapshot: &[u8],
    ) -> Result<(), StoreError> {
        self.inner.put_snapshot(document, up_to, snapshot).await?;
        drop(self.held_snapshots.lock().await);
        Ok(())
    }

    async fn trim(&self, document: DocumentId) -> Result<u64, StoreError> {
        self.inner.trim(document).await
    }
}

/// Keeps `stranger` out, lets `reader` read, and lets everyone else write; nothing `muted`
/// writes gets through. It fails when `unknown` opens and when `unchecked` writes. `set`
/// changes its answer for one name, and `asked` is what it saw of every update.
#[derive(Clone, Default)]
pub struct NamedGate {
    told: Arc<Guarded<HashMap<&'static str, DocumentAccess>>>,
    asked: Arc<Guarded<Vec<(String, String)>>>,
}

impl NamedGate {
    /// From now on `principal` opens with `access`, and its updates pass only when that writes.
    pub fn set(&self, principal: &'static str, access: DocumentAccess) {
        self.told
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(principal, access);
    }

    /// From now on `principal` is answered as before anything was `set` for it.
    pub fn unset(&self, principal: &'static str) {
        self.told
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(principal);
    }

    /// The text before and after each update the update rule was asked about, oldest first.
    pub fn asked(&self) -> Vec<(String, String)> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn told(&self, principal: &str) -> Option<DocumentAccess> {
        self.told
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(principal)
            .copied()
    }
}

impl DocumentGate for NamedGate {
    type Principal = &'static str;

    async fn open(
        &self,
        principal: &&'static str,
        _document: DocumentId,
    ) -> Result<DocumentAccess, AnyError> {
        if let Some(access) = self.told(principal) {
            return Ok(access);
        }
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
        before: &SharedDocument,
        after: &SharedDocument,
    ) -> Result<bool, AnyError> {
        let seen = (text_of(&before.snapshot()), text_of(&after.snapshot()));
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(seen);
        if *principal == "unchecked" {
            return Err(out_of_reach());
        }
        Ok(self
            .told(principal)
            .map_or(*principal != "muted", DocumentAccess::writes))
    }
}

/// Shows a principal under its name: `ada` has the id `id-of-ada` and the colour
/// `colour-of-ada`.
pub struct NamedIdentities;

impl DocumentIdentities<&'static str> for NamedIdentities {
    async fn identity(&self, principal: &&'static str) -> Result<PresenceIdentity, AnyError> {
        Ok(PresenceIdentity::new(
            format!("id-of-{principal}"),
            *principal,
            format!("colour-of-{principal}"),
        ))
    }
}

/// One person: an editor, which is a plain Yjs document as a browser holds one, and a
/// connection to a hub.
pub struct Client {
    editor: Doc,
    writer: u64,
    connection: Arc<Connection>,
    requests: u64,
    presence_clock: u32,
    shown: Vec<Shown>,
    closed_out: Vec<DocumentId>,
}

impl Client {
    /// A client of `principal` (`None` for one that has not signed in) whose editor writes as
    /// `writer`.
    pub fn new(principal: Option<&'static str>, writer: u64) -> Self {
        Self::with_queue(principal, writer, 64)
    }

    /// A client whose connection holds at most `capacity` unread messages.
    pub fn with_queue(principal: Option<&'static str>, writer: u64, capacity: usize) -> Self {
        Self {
            editor: Doc::with_client_id(writer),
            writer,
            connection: Arc::new(MemoryConnection::new(principal, capacity)),
            requests: 0,
            presence_clock: 0,
            shown: Vec::new(),
            closed_out: Vec::new(),
        }
    }

    /// Whether the hub has not ended the client's connection.
    pub fn is_connected(&self) -> bool {
        self.connection.is_connected()
    }

    /// Tells `hub` the connection is lost, as a transport does once it has ended, and
    /// connects again: the editor keeps what it holds. Answers the connection that was lost.
    pub async fn reconnect(&mut self, hub: &Hub) -> Arc<Connection> {
        on_a_task(hub.lost(&self.connection)).await;
        let principal = self.connection.principal().copied();
        let again = Arc::new(MemoryConnection::new(principal, 64));
        std::mem::replace(&mut self.connection, again)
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

    /// Deletes all of the editor's text and returns the update it makes.
    pub fn erased(&self) -> Vec<u8> {
        let before = self.editor.transact().state_vector();
        let body = self.editor.get_or_insert_text("body");
        {
            let mut txn = self.editor.transact_mut();
            let end = body.len(&txn);
            body.remove_range(&mut txn, 0, end);
        }
        self.editor.transact().encode_state_as_update_v1(&before)
    }

    /// What the editor holds that a document at `state_vector` lacks, as one update.
    pub fn since(&self, state_vector: &[u8]) -> Vec<u8> {
        let theirs = StateVector::decode_v1(state_vector).expect("a state vector");
        self.editor.transact().encode_state_as_update_v1(&theirs)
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

    /// Shows `state` on `document` as the editor's own Yjs client, as an editor's awareness
    /// does, and returns the hub's answer.
    pub async fn show(&mut self, hub: &Hub, document: DocumentId, state: &Value) -> ServerMessage {
        self.show_as(hub, document, self.writer, state).await
    }

    /// Shows `state` on `document` as the Yjs client `client`.
    pub async fn show_as(
        &mut self,
        hub: &Hub,
        document: DocumentId,
        client: u64,
        state: &Value,
    ) -> ServerMessage {
        self.presence_clock += 1;
        let entry = AwarenessUpdateEntry {
            clock: self.presence_clock,
            json: state.to_string().into(),
        };
        let update = AwarenessUpdate {
            clients: HashMap::from([(ClientID::new(client), entry)]),
        };
        let presence = EncodedBytes::encode(&update.encode_v1());
        self.ask(hub, |request_id| ClientMessage::Presence {
            request_id,
            document,
            presence,
        })
        .await
    }

    /// Every presence push the client was sent since it was last asked, oldest first; the
    /// updates that wait on the connection are applied.
    pub fn presences(&mut self) -> Vec<Shown> {
        self.catch_up();
        std::mem::take(&mut self.shown)
    }

    /// The documents the hub closed for the client since it was last asked, oldest first; the
    /// updates that wait on the connection are applied.
    pub fn closed_out(&mut self) -> Vec<DocumentId> {
        self.catch_up();
        std::mem::take(&mut self.closed_out)
    }

    /// Applies every update of others that waits on the connection, and says which documents
    /// they were for; the presence of others is kept for `presences`, and what the hub closed
    /// for `closed_out`.
    pub fn catch_up(&mut self) -> Vec<DocumentId> {
        let mut documents = Vec::new();
        while let Some(message) = self.connection.received() {
            match message {
                ServerMessage::Push(ServerPush::Update { document, update }) => {
                    self.apply(&update.decode(LIMIT).expect("base64"));
                    documents.push(document);
                }
                ServerMessage::Push(ServerPush::Presence { presence, .. }) => self.note(&presence),
                ServerMessage::Push(ServerPush::Closed { document }) => {
                    self.closed_out.push(document);
                }
                other => panic!("an answer nobody asked for: {other:?}"),
            }
        }
        documents
    }

    /// Keeps a presence push as an editor's awareness reads it.
    fn note(&mut self, presence: &EncodedBytes) {
        let bytes = presence.decode(LIMIT).expect("base64");
        let update = AwarenessUpdate::decode_v1(&bytes).expect("an awareness update");
        let mut shown: Shown = update
            .clients
            .iter()
            .map(|(client, entry)| (client.get(), from_str(&entry.json).expect("json")))
            .collect();
        shown.sort_by_key(|(client, _)| *client);
        self.shown.push(shown);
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
    pub async fn ask(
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
                ServerMessage::Push(ServerPush::Presence { presence, .. }) => self.note(&presence),
                ServerMessage::Push(ServerPush::Closed { document }) => {
                    self.closed_out.push(document);
                }
                answer => return answer,
            }
        }
    }
}

/// Lets everyone who signed in write: the gate of a hub mounted on a `WsServer`.
pub struct Everyone;

impl DocumentGate for Everyone {
    type Principal = AuthenticatedPrincipal;

    async fn open(
        &self,
        _: &AuthenticatedPrincipal,
        _: DocumentId,
    ) -> Result<DocumentAccess, AnyError> {
        Ok(DocumentAccess::Write)
    }

    async fn update(
        &self,
        _: &AuthenticatedPrincipal,
        _: DocumentId,
        _before: &SharedDocument,
        _after: &SharedDocument,
    ) -> Result<bool, AnyError> {
        Ok(true)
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
/// The text of a snapshot with its format: what is bold reads in upper case, so two documents
/// read the same when they show the same words in the same format.
pub fn rendered(update: &[u8]) -> String {
    let reader = Doc::new();
    let update = Update::decode_v1(update).expect("an update");
    reader
        .transact_mut()
        .apply_update(update)
        .expect("the update applies");
    let body = reader.get_or_insert_text("body");
    let txn = reader.transact();
    body.diff(&txn, YChange::identity)
        .into_iter()
        .map(|part| {
            let words = part.insert.to_string(&txn);
            match part.attributes {
                Some(format) if format.contains_key("bold") => words.to_uppercase(),
                _ => words,
            }
        })
        .collect()
}

pub fn empty_state_vector() -> Vec<u8> {
    StateVector::default().encode_v1()
}

/// A hub is asked on a task of the connection, so what it answers with must be `Send`.
fn on_a_task<T>(asked: impl Future<Output = T> + Send) -> impl Future<Output = T> {
    asked
}
