//! [`DocumentHub`]: the server side of co-editing.

use crate::hub::hub_limits::HubLimits;
use crate::hub::open_document::{OpenDocument, deliver};
use crate::hub::presence::{NOT_THE_SENDERS, Presence};
use crate::hub::{
    DocumentAccess, DocumentActor, DocumentBus, DocumentClock, DocumentConnection, DocumentGate,
    DocumentHubBuilder, DocumentIdentities, DocumentProjection, HubError, LocalDocumentBus,
    NoProjection, UnnamedIdentities,
};
use crate::wire::{ClientMessage, EncodedBytes, ReplyStatus, ServerMessage, ServerPush};
use crate::{DocumentId, DocumentStore, SharedDocument};
use fundamental_core::AnyError;
use futures::lock::{Mutex as DocumentLock, OwnedMutexGuard};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tracing::{debug, error, instrument};

/// Keeps the people who have a document open in step: it answers an open with what the client
/// lacks, applies each update, appends it to the store and sends it to the others.
///
/// A [`DocumentHubBuilder`] makes one. Every answer goes out
/// on the connection the message came from. A hub knows a connection by
/// the `Arc` it is handed in: hand in the same one for every message of a connection, and to
/// [`lost`](Self::lost) once the connection has ended.
///
/// A document stays in memory while a connection has it open, and loads from the store again
/// on the next open.
///
/// Hubs on one store stay in step over a [`DocumentBus`]: each publishes what it accepted and
/// passes on what [`relay`](Self::relay) is brought from the others. A hub built without a
/// bus is alone on its own.
///
/// Presence, who is on a document and where their cursor is, goes to the document's
/// subscribers under the identity the hub's [`DocumentIdentities`] give, and is never stored.
/// [`tick`](Self::tick) sends what the hub held back and takes away the presence of a
/// connection that went silent; one that left is gone for the others at once.
///
/// After an app changed who may read or write a document it calls
/// [`recheck`](Self::recheck), which asks the gate again for everyone who has it open.
///
/// The app's [`DocumentProjection`] is shown the document after each update the hub accepts,
/// in the store's unit of work that appends the update: when it fails the update is not kept,
/// nobody is sent it and its sender is answered `refused`. A hub built without one projects
/// nothing. [`apply`](Self::apply) takes a change the app's own code made on the server down
/// the same path, and [`reproject`](Self::reproject) shows the projection a document again.
///
/// A log that grew past the hub's [`CompactionPolicy`](crate::hub::CompactionPolicy) is
/// compacted after the update that took it there was acknowledged; [`compact`](Self::compact)
/// does it when asked.
///
/// # Example
/// ```rust
/// use fundamental_core::{AnyError, Identifier};
/// use fundamental_yrs::hub::{
///     DocumentAccess, DocumentGate, DocumentHubBuilder, HandSetClock, MemoryConnection,
/// };
/// use fundamental_yrs::wire::{ClientMessage, EncodedBytes, ReplyStatus, ServerMessage};
/// use fundamental_yrs::{DocumentId, MemoryDocumentStore, SharedDocument};
/// use std::sync::Arc;
/// use uuid::Uuid;
///
/// /// Lets everyone who signed in write.
/// struct Everyone;
///
/// impl DocumentGate for Everyone {
///     type Principal = &'static str;
///
///     async fn open(&self, _: &&'static str, _: DocumentId) -> Result<DocumentAccess, AnyError> {
///         Ok(DocumentAccess::Write)
///     }
///
///     async fn update(
///         &self,
///         _: &&'static str,
///         _: DocumentId,
///         _before: &SharedDocument,
///         _after: &SharedDocument,
///     ) -> Result<bool, AnyError> {
///         Ok(true)
///     }
/// }
///
/// # tokio::runtime::Builder::new_current_thread().build().expect("a runtime").block_on(async {
/// let hub = DocumentHubBuilder::new(MemoryDocumentStore::new(), Everyone, HandSetClock::new())
///     .build();
/// let ada = Arc::new(MemoryConnection::new(Some("ada"), 16));
/// let document = DocumentId::from_inner(Uuid::nil());
///
/// let state_vector = EncodedBytes::encode(&SharedDocument::new(document).state_vector());
/// hub.handle(&ada, ClientMessage::Open { request_id: 1, document, state_vector }).await;
///
/// let Some(ServerMessage::Answer { request_id: 1, status, .. }) = ada.received() else {
///     panic!("an open is answered");
/// };
/// assert_eq!(status, ReplyStatus::Acknowledged);
/// # });
/// ```
pub struct DocumentHub<S, G, K, C, B = LocalDocumentBus, I = UnnamedIdentities, X = NoProjection> {
    store: S,
    gate: G,
    clock: K,
    bus: B,
    identities: I,
    projection: X,
    limits: HubLimits,
    documents: Mutex<HashMap<DocumentId, Held<C>>>,
    connections: Mutex<HashMap<usize, Opened<C>>>,
}

impl<S, G, K, C, B, I, X> DocumentHub<S, G, K, C, B, I, X>
where
    S: DocumentStore,
    G: DocumentGate,
    K: DocumentClock,
    C: DocumentConnection<Principal = G::Principal>,
    B: DocumentBus,
    I: DocumentIdentities<G::Principal>,
    X: DocumentProjection<S::UnitOfWork, G::Principal>,
{
    pub(crate) fn new(parts: DocumentHubBuilder<S, G, K, B, I, X>) -> Self {
        Self {
            store: parts.store,
            gate: parts.gate,
            clock: parts.clock,
            bus: parts.bus,
            identities: parts.identities,
            projection: parts.projection,
            limits: parts.limits,
            documents: Mutex::default(),
            connections: Mutex::default(),
        }
    }

    /// Does what `message` asks and answers on `connection` with the message's `request_id`.
    ///
    /// An open that is let in is answered with what the client lacks and the hub's state
    /// vector. An update is acknowledged once the store has it and the other connections with
    /// the document open were sent it. What is refused changes nothing and is answered
    /// `refused`, or `closed` when the connection does not have the document open: that one
    /// answer is given to a connection that has not signed in, to one the gate keeps out and
    /// for a document that was never opened, so it does not say whether a document exists.
    /// Why something was refused is logged, never sent.
    ///
    /// An update is tried on a copy of the document, so one that is rejected halfway leaves
    /// the hub's document as it was. A connection that does not take a message is ended, and
    /// holds up nobody: the others are sent theirs.
    ///
    /// The gate's update rule is asked for every update of a connection that opened with
    /// write access, after the update and the document it makes passed the
    /// [`limits`](crate::hub::DocumentHubBuilder::limits); a connection that opened with read
    /// access is refused without asking it. A client whose update was refused opens the
    /// document again to get the hub's state.
    ///
    /// An update the gate let through is appended and the hub's
    /// [`projection`](crate::hub::DocumentHubBuilder::projection) is shown the document it
    /// makes, who sent it (the connection's principal) and the time of the hub's clock, in one
    /// unit of work of the store. When the projection fails nothing is kept and the update is
    /// answered `refused`.
    ///
    /// A presence is the sender's own state in Yjs's awareness encoding, at most
    /// [`max_presence_bytes`](crate::hub::DocumentHubBuilder::max_presence_bytes) long. The
    /// hub puts the identity of the connection's principal in the place of the state's `user`
    /// and sends it to the others who have the document open, at most one in 50 milliseconds
    /// for one connection: what comes sooner waits for [`tick`](Self::tick), and only the last
    /// is sent. A connection that opens a document is sent everyone who is there, after its
    /// answer. A presence of a Yjs client another connection is shown as is refused, also
    /// when it would take that presence away. When a connection leaves a document, by a
    /// close, by [`lost`](Self::lost) or because it took no message, the others are sent its
    /// state as `null` at once, and what the hub still held of it is never sent.
    ///
    /// One connection may have only so many documents open at once
    /// ([`max_open_documents`](crate::hub::DocumentHubBuilder::max_open_documents)); an open
    /// past that is answered `closed`. An open that is answered `closed` also ends what an
    /// earlier open of that document on the connection began.
    #[instrument(
        level = "debug",
        skip_all,
        fields(document = %message.document(), request_id = message.request_id())
    )]
    pub async fn handle(&self, connection: &Arc<C>, message: ClientMessage) {
        let request_id = message.request_id();
        let opening = matches!(message, ClientMessage::Open { .. });
        let Err(refusal) = self.served(connection, message).await else {
            return;
        };
        let status = if opening || refusal.closes() {
            ReplyStatus::Closed
        } else {
            ReplyStatus::Refused
        };
        refused(&refusal, status);
        deliver(&**connection, ServerMessage::answer(request_id, status));
    }

    /// Does what `message` asks and sends its answer, or says why not; then nothing was sent.
    async fn served(&self, connection: &Arc<C>, message: ClientMessage) -> Result<(), HubError> {
        let principal = connection.principal().ok_or(HubError::NoPrincipal)?;
        match message {
            ClientMessage::Open {
                request_id,
                document,
                state_vector,
            } => {
                let theirs = Theirs {
                    request_id,
                    document,
                    bytes: state_vector,
                };
                self.open(connection, principal, theirs).await
            }
            ClientMessage::Update {
                request_id,
                document,
                update,
            } => {
                let theirs = Theirs {
                    request_id,
                    document,
                    bytes: update,
                };
                self.update(connection, principal, theirs).await
            }
            ClientMessage::Close {
                request_id,
                document,
            } => {
                self.close(connection, request_id, document).await;
                Ok(())
            }
            ClientMessage::Presence {
                request_id,
                document,
                presence,
            } => {
                let theirs = Theirs {
                    request_id,
                    document,
                    bytes: presence,
                };
                self.presence(connection, principal, theirs).await
            }
        }
    }

    /// Opens the document for the connection. An open that fails leaves the connection without
    /// the document, as its answer `closed` says: a subscription of an earlier open ends too.
    #[instrument(level = "debug", skip_all)]
    async fn open(
        &self,
        connection: &Arc<C>,
        principal: &G::Principal,
        theirs: Theirs,
    ) -> Result<(), HubError> {
        let document = theirs.document;
        let opened = self.let_in(connection, principal, theirs).await;
        if opened.is_err() && self.leave(connection, document).await {
            debug!("the open failed and ended the connection's earlier subscription");
        }
        opened
    }

    /// Asks the gate, loads the document if nobody has it open, and subscribes the connection
    /// with the answer it is sent, so it misses no update after it.
    async fn let_in(
        &self,
        connection: &Arc<C>,
        principal: &G::Principal,
        theirs: Theirs,
    ) -> Result<(), HubError> {
        let document = theirs.document;
        let access = self
            .gate
            .open(principal, document)
            .await
            .map_err(|cause| HubError::Gate { cause })?;
        if !access.reads() {
            return Err(HubError::Denied);
        }
        let state_vector = theirs.bytes.decode(self.limits.max_message_bytes)?;
        let mut open = self.loaded(document).await?;
        let answered = self
            .opening(connection, &open, theirs.request_id, &state_vector)
            .map(|answer| {
                if deliver(&**connection, answer) {
                    open.subscribe(connection, access.writes());
                    debug!(writes = access.writes(), "the document is open");
                }
            });
        if answered.is_ok()
            && open.writes(connection).is_some()
            && let Some(there) = open.present(connection)
        {
            deliver(&**connection, there);
        }
        self.settle(connection, document, &open);
        answered
    }

    /// The answer to an open of `open` with `state_vector`, once the connection is counted as
    /// having the document open.
    fn opening(
        &self,
        connection: &Arc<C>,
        open: &OpenDocument<C>,
        request_id: u64,
        state_vector: &[u8],
    ) -> Result<ServerMessage, HubError> {
        let missing = open.document().update_since(state_vector)?;
        let ours = open.document().state_vector();
        self.admit(connection, open.document().id())?;
        Ok(ServerMessage::opened(request_id, &missing, &ours))
    }

    /// Holds the update to the limits, tries it on a copy, holds the copy to its limit, asks
    /// the gate, appends the update and projects the copy in one unit of work, and only then
    /// makes the copy the hub's document and tells the others. The document is held from the first step to the last, so updates of one
    /// document are checked and kept one after the other.
    #[instrument(level = "debug", skip_all)]
    async fn update(
        &self,
        connection: &Arc<C>,
        principal: &G::Principal,
        theirs: Theirs,
    ) -> Result<(), HubError> {
        let document = theirs.document;
        let mut open = self.locked(document).await.ok_or(HubError::NotOpen)?;
        let writes = open.writes(connection).ok_or(HubError::NotOpen)?;
        let started = self.clock.now();
        open.heard(connection, started);
        if !writes {
            return Err(HubError::Denied);
        }
        let most = self.limits.document.max_update_bytes;
        let update = theirs
            .bytes
            .decode(most.min(self.limits.max_message_bytes))?;
        let after = self.tried(&open, &update)?;
        let allowed = self
            .gate
            .update(principal, document, open.document(), &after)
            .await
            .map_err(|cause| HubError::Gate { cause })?;
        if !allowed {
            return Err(HubError::Denied);
        }
        let actor = DocumentActor::Principal(principal);
        let sequence = self.kept(actor, &after, &update).await?;
        open.replace(after);
        open.logged(update.len());
        let push = ServerPush::Update {
            document,
            update: theirs.bytes,
        };
        open.push_to_others(connection, &ServerMessage::Push(push));
        let acknowledged = ServerMessage::answer(theirs.request_id, ReplyStatus::Acknowledged);
        deliver(&**connection, acknowledged);
        if let Err(cause) = self.bus.publish(document, &update).await {
            unpublished(&cause);
        }
        let took_ms = self.clock.now().duration_since(started).as_millis();
        debug!(
            sequence,
            bytes = update.len(),
            took_ms,
            "the update is kept"
        );
        let due = open.is_due(self.limits.compaction);
        drop(open);
        self.tidied(document, due).await;
        Ok(())
    }

    /// A copy of the hub's document with `update` applied, held to the limit on a document.
    fn tried(&self, open: &OpenDocument<C>, update: &[u8]) -> Result<SharedDocument, HubError> {
        let mut after = open
            .document()
            .copy()
            .map_err(|cause| HubError::Unreadable { cause })?;
        after.apply_update(update)?;
        let bytes = after.snapshot().len();
        let limit = self.limits.document.max_document_bytes;
        if bytes > limit {
            return Err(HubError::DocumentTooLarge { bytes, limit });
        }
        Ok(after)
    }

    /// Applies `update`, a change the app's own code made on the server, to `document`: it is
    /// appended and projected in one unit of work as a client's update is, with `actor` as
    /// who made it, and sent to everyone who has the document open and to the other hubs on
    /// the bus. The document need not be open: it is loaded from the store for the change.
    ///
    /// The gate is not asked and the update is not held to the bound on a client's update,
    /// since the app's code is not a client; the bound on the document holds. No message of
    /// a client ends here: a client's update goes through [`handle`](Self::handle), with its
    /// connection's principal as the actor.
    ///
    /// # Errors
    /// A [`HubError`] when the update is not one or makes the document too large, or when the
    /// store or the projection failed; then nothing is kept and nobody is sent anything.
    #[instrument(level = "debug", skip_all, fields(document = %document, bytes = update.len()))]
    pub async fn apply(
        &self,
        document: DocumentId,
        update: &[u8],
        actor: DocumentActor<'_, G::Principal>,
    ) -> Result<(), HubError> {
        let mut open = self.loaded(document).await?;
        let applied = self.applied(&mut open, update, actor).await;
        self.released(document, &open);
        let due = applied.is_ok() && open.is_due(self.limits.compaction);
        drop(open);
        self.tidied(document, due).await;
        applied
    }

    /// Compacts the log of `document`: writes a snapshot that stands for every update the
    /// store has of it, then removes those updates, and answers how many it removed. The hub
    /// does this on its own after an update that takes the log past its
    /// [`CompactionPolicy`](crate::hub::CompactionPolicy), once that update is acknowledged.
    ///
    /// The document stays open for everyone meanwhile: an update that comes during a
    /// compaction is after the snapshot in the log. A compaction that stopped after its
    /// snapshot left a document that loads the same, and the next one removes what it left.
    /// A snapshot the app kept earlier still opens, since a snapshot needs no log.
    ///
    /// # Errors
    /// A [`HubError`] when the store failed or the stored document does not open; the
    /// document loads as before.
    #[instrument(level = "debug", skip_all, fields(document = %document))]
    pub async fn compact(&self, document: DocumentId) -> Result<u64, HubError> {
        let stored = self.store.load(document).await?;
        let up_to = stored.sequence();
        if stored.updates().is_empty() {
            debug!(up_to, "the snapshot already stands for the whole log");
        } else {
            let unreadable = |cause| HubError::Unreadable { cause };
            let snapshot = stored.open(document).map_err(unreadable)?.snapshot();
            self.store.put_snapshot(document, up_to, &snapshot).await?;
        }
        let removed = self.store.trim(document).await?;
        debug!(up_to, removed, "the log is compacted");
        Ok(removed)
    }

    /// Compacts the log of `document` when it is `due`. A compaction that fails is logged and
    /// costs nothing but the longer log: the update that brought it is kept and acknowledged.
    async fn tidied(&self, document: DocumentId, due: bool) {
        if !due {
            return;
        }
        debug!("the log grew past the policy");
        if let Err(cause) = self.compact(document).await {
            uncompacted(&cause);
        }
    }

    /// Keeps the server's `update` and tells everyone, with the document held.
    async fn applied(
        &self,
        open: &mut OpenDocument<C>,
        update: &[u8],
        actor: DocumentActor<'_, G::Principal>,
    ) -> Result<(), HubError> {
        let after = self.tried(open, update)?;
        let document = after.id();
        let sequence = self.kept(actor, &after, update).await?;
        open.replace(after);
        open.logged(update.len());
        let push = ServerPush::Update {
            document,
            update: EncodedBytes::encode(update),
        };
        open.push_to_all(&ServerMessage::Push(push));
        if let Err(cause) = self.bus.publish(document, update).await {
            unpublished(&cause);
        }
        debug!(sequence, "the server's update is kept");
        Ok(())
    }

    /// Shows the projection `document` as the store holds it, in a unit of work of its own,
    /// with [`DocumentActor::Server`] as the actor: for an app that changed its read tables
    /// and fills them again. Nobody need have the document open, and its log stays as it is.
    ///
    /// # Errors
    /// A [`HubError`] when the store or the projection failed, or the stored document does
    /// not open; then the projection kept nothing.
    #[instrument(level = "debug", skip_all, fields(document = %document))]
    pub async fn reproject(&self, document: DocumentId) -> Result<(), HubError> {
        let open = self.loaded(document).await?;
        let projected = self.projected(open.document()).await;
        self.released(document, &open);
        projected
    }

    /// Shows the projection `document` in a unit of work that holds nothing else.
    async fn projected(&self, document: &SharedDocument) -> Result<(), HubError> {
        let mut work = self.store.begin().await?;
        self.projection
            .project(
                &mut work,
                document,
                DocumentActor::Server,
                self.clock.time(),
            )
            .await
            .map_err(|cause| HubError::Projection { cause })?;
        Ok(self.store.commit(work).await?)
    }

    /// Appends `update` and shows the projection `after`, the document it makes, in one unit
    /// of work; answers the update's sequence number. A step that fails drops the unit of
    /// work, so nothing of it is kept.
    #[instrument(level = "debug", skip_all, fields(bytes = update.len()))]
    async fn kept(
        &self,
        actor: DocumentActor<'_, G::Principal>,
        after: &SharedDocument,
        update: &[u8],
    ) -> Result<u64, HubError> {
        let mut work = self.store.begin().await?;
        let sequence = self.store.append_in(&mut work, after.id(), update).await?;
        self.projection
            .project(&mut work, after, actor, self.clock.time())
            .await
            .map_err(|cause| HubError::Projection { cause })?;
        self.store.commit(work).await?;
        Ok(sequence)
    }

    /// Reads the connection's presence, stamps it with the identity of its principal and
    /// shows it to the others on the document. Nothing goes to the store.
    #[instrument(level = "debug", skip_all)]
    async fn presence(
        &self,
        connection: &Arc<C>,
        principal: &G::Principal,
        theirs: Theirs,
    ) -> Result<(), HubError> {
        let mut open = self
            .locked(theirs.document)
            .await
            .ok_or(HubError::NotOpen)?;
        open.writes(connection).ok_or(HubError::NotOpen)?;
        let sent = theirs.bytes.decode(self.limits.max_presence_bytes)?;
        let known = open.identity(connection).cloned();
        let identity = match known {
            Some(known) => known,
            None => self
                .identities
                .identity(principal)
                .await
                .map_err(|cause| HubError::Identity { cause })?,
        };
        let bytes = sent.len();
        let not_presence = |detail| HubError::NotPresence { bytes, detail };
        let presence = Presence::read(&sent, &identity).map_err(not_presence)?;
        if !open.show(connection, identity, presence, self.clock.now()) {
            return Err(not_presence(NOT_THE_SENDERS));
        }
        let acknowledged = ServerMessage::answer(theirs.request_id, ReplyStatus::Acknowledged);
        deliver(&**connection, acknowledged);
        Ok(())
    }

    /// Does what is due by the hub's clock. It sends what the hub held back: the last
    /// presence of each connection that showed several within 50 milliseconds. And it takes
    /// away the presence of a connection that sent neither a presence nor an update for the
    /// document in 30 seconds: the others are sent its state as `null`, and it is shown again
    /// with its next presence. Call it every 50 milliseconds or so, as
    /// [`routes`](Self::routes) does.
    #[instrument(level = "debug", skip_all)]
    pub async fn tick(&self) {
        let now = self.clock.now();
        let held: Vec<_> = self
            .documents()
            .iter()
            .map(|(document, held)| (*document, Arc::clone(held)))
            .collect();
        for (document, held) in held {
            if let Some(mut open) = self.current(document, held).await {
                open.end_silent(now);
                open.show_held(now);
            }
        }
    }

    /// Asks the gate's `open` again for every connection that has `document` open. Call it
    /// after access to the document changed.
    ///
    /// A connection that may no longer read is closed out of the document: it is sent the
    /// push `document.closed` and nothing more about the document, and its presence is gone
    /// for the others. One that may only read stays, and its updates are refused from then
    /// on. A connection without a principal and one the gate fails for count as without
    /// access; the failure is logged as an error. Nothing happens when nobody has the
    /// document open here.
    #[instrument(level = "debug", skip_all, fields(document = %document))]
    pub async fn recheck(&self, document: DocumentId) {
        let Some(mut open) = self.locked(document).await else {
            debug!("nobody has the document open here");
            return;
        };
        for connection in open.connections() {
            let access = self.access(&connection, document).await;
            if !access.writes() {
                open.read_only(&connection);
            }
            if access.reads() || !open.unsubscribe(&connection) {
                continue;
            }
            debug!("a connection that may no longer read is closed out of the document");
            let closed = ServerPush::Closed { document };
            deliver(&*connection, ServerMessage::Push(closed));
            self.settle(&connection, document, &open);
        }
    }

    /// What the gate now lets `connection` do with `document`: nothing when the connection
    /// has no principal or the gate fails.
    async fn access(&self, connection: &Arc<C>, document: DocumentId) -> DocumentAccess {
        let Some(principal) = connection.principal() else {
            return DocumentAccess::No;
        };
        let asked = self.gate.open(principal, document).await;
        asked.unwrap_or_else(|cause| {
            refused(&HubError::Gate { cause }, ReplyStatus::Closed);
            DocumentAccess::No
        })
    }

    /// Ends the connection's subscription; leaving a document that is not open is no error.
    #[instrument(level = "debug", skip_all)]
    async fn close(&self, connection: &Arc<C>, request_id: u64, document: DocumentId) {
        let was_open = self.leave(connection, document).await;
        debug!(was_open, "the connection left the document");
        let acknowledged = ServerMessage::answer(request_id, ReplyStatus::Acknowledged);
        deliver(&**connection, acknowledged);
    }

    /// Leaves every document `connection` has open, where its presence is gone for the others
    /// at once. Call it once the connection has ended, however it ended: until then the hub
    /// keeps the connection and its documents.
    #[instrument(level = "debug", skip_all)]
    pub async fn lost(&self, connection: &Arc<C>) {
        let opened = self.connections().remove(&address(connection));
        let documents = opened.map(|opened| opened.documents).unwrap_or_default();
        for document in &documents {
            self.leave(connection, *document).await;
        }
        debug!(
            documents = documents.len(),
            "the lost connection left its documents"
        );
    }

    /// Waits for the next update another hub on the bus accepted and sends it to the
    /// connections that have its document open on this hub; an update of a document nobody
    /// has open here is passed over, since the store has it, and one that comes while the
    /// document is loading waits for the load. Answers `false` once the bus has
    /// closed. Run it in a loop on a task of its own, as
    /// [`routes`](Self::routes) does: `while hub.relay().await {}`.
    #[instrument(level = "debug", skip_all)]
    pub async fn relay(&self) -> bool {
        let Some((document, update)) = self.bus.next().await else {
            debug!("the bus has closed");
            return false;
        };
        if let Err(refusal) = self.relayed(document, &update).await {
            failed(&refusal, ReplyStatus::Refused);
        }
        true
    }

    /// Makes `update`, which another hub accepted, part of the hub's `document` and sends it
    /// to everyone who has it open here.
    #[instrument(level = "debug", skip_all, fields(document = %document, bytes = update.len()))]
    async fn relayed(&self, document: DocumentId, update: &[u8]) -> Result<(), HubError> {
        let Some(mut open) = self.locked(document).await else {
            debug!("nobody has the document open here");
            return Ok(());
        };
        let unreadable = |cause| HubError::Unreadable { cause };
        let mut after = open.document().copy().map_err(unreadable)?;
        after.apply_update(update).map_err(unreadable)?;
        open.replace(after);
        open.logged(update.len());
        let push = ServerPush::Update {
            document,
            update: EncodedBytes::encode(update),
        };
        open.push_to_all(&ServerMessage::Push(push));
        Ok(())
    }

    /// Ends the subscription of `connection` to `document`, and says whether it had one.
    async fn leave(&self, connection: &Arc<C>, document: DocumentId) -> bool {
        let Some(mut open) = self.locked(document).await else {
            return false;
        };
        let was_open = open.unsubscribe(connection);
        self.settle(connection, document, &open);
        was_open
    }

    /// Counts `document` as open on `connection`, unless that is one more than a connection
    /// may have open.
    fn admit(&self, connection: &Arc<C>, document: DocumentId) -> Result<(), HubError> {
        let limit = self.limits.max_open_documents;
        let mut connections = self.connections();
        let opened = connections
            .entry(address(connection))
            .or_insert_with(|| Opened {
                _connection: Arc::clone(connection),
                documents: HashSet::new(),
            });
        if opened.documents.len() >= limit && !opened.documents.contains(&document) {
            return Err(HubError::TooManyOpen { limit });
        }
        opened.documents.insert(document);
        Ok(())
    }

    /// Brings the hub's books in line with `open`, which the caller holds locked: a connection
    /// that is not subscribed does not count as having the document open, and a document
    /// nobody has open leaves memory.
    fn settle(&self, connection: &Arc<C>, document: DocumentId, open: &OpenDocument<C>) {
        if open.writes(connection).is_none() {
            self.forget(connection, document);
        }
        self.released(document, open);
    }

    /// Takes `open`, which the caller holds locked, out of memory when nobody has it open.
    fn released(&self, document: DocumentId, open: &OpenDocument<C>) {
        if open.is_unused() {
            self.documents().remove(&document);
            debug!("the document nobody has open left memory");
        }
    }

    /// No longer counts `document` as open on `connection`, nor a connection with nothing open.
    fn forget(&self, connection: &Arc<C>, document: DocumentId) {
        let mut connections = self.connections();
        let Entry::Occupied(mut opened) = connections.entry(address(connection)) else {
            return;
        };
        opened.get_mut().documents.remove(&document);
        if opened.get().documents.is_empty() {
            opened.remove();
        }
    }

    /// The document locked, loaded from the store when it is not in memory. Opens of one
    /// document at once share one load.
    async fn loaded(&self, document: DocumentId) -> Result<Locked<C>, HubError> {
        loop {
            if let Some(place) = self.placed(document) {
                return self.filled(document, place).await;
            }
            if let Some(open) = self.locked(document).await {
                return Ok(open);
            }
        }
    }

    /// The document locked, when it is in memory.
    async fn locked(&self, document: DocumentId) -> Option<Locked<C>> {
        self.current(document, self.held(document)?).await
    }

    /// Locks `held`, and answers it when it is still the hub's document: one that left memory
    /// while the lock was waited for is nobody's, and a document leaves memory only under
    /// its lock.
    async fn current(&self, document: DocumentId, held: Held<C>) -> Option<Locked<C>> {
        let open = Arc::clone(&held).lock_owned().await;
        self.held(document)
            .is_some_and(|now| Arc::ptr_eq(&now, &held))
            .then_some(open)
    }

    /// Holds the place of a document that is not in memory and answers it locked, from before
    /// its load starts: an open or an update from the bus that comes meanwhile waits on it.
    fn placed(&self, document: DocumentId) -> Option<Locked<C>> {
        let mut documents = self.documents();
        let Entry::Vacant(vacant) = documents.entry(document) else {
            return None;
        };
        let empty = OpenDocument::new(SharedDocument::new(document));
        let held = Arc::new(DocumentLock::new(empty));
        let place = held.try_lock_owned();
        vacant.insert(held);
        place
    }

    /// Loads `document` from the store into its locked `place`. A load that fails, or is
    /// dropped halfway, takes the place out of the hub's map before anyone waiting on it is
    /// let in, so the empty document it held is never anyone's.
    #[instrument(level = "debug", skip_all)]
    async fn filled(
        &self,
        document: DocumentId,
        mut place: Locked<C>,
    ) -> Result<Locked<C>, HubError> {
        let given_back = GivenBack {
            documents: &self.documents,
            document,
        };
        let stored = self.store.load(document).await?;
        let loaded = stored
            .open(document)
            .map_err(|cause| HubError::Unreadable { cause })?;
        debug!("the document is loaded from the store");
        std::mem::forget(given_back);
        place.replace(loaded);
        for update in stored.updates() {
            place.logged(update.len());
        }
        Ok(place)
    }

    fn held(&self, document: DocumentId) -> Option<Held<C>> {
        self.documents().get(&document).cloned()
    }

    fn documents(&self) -> MutexGuard<'_, HashMap<DocumentId, Held<C>>> {
        self.documents
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn connections(&self) -> MutexGuard<'_, HashMap<usize, Opened<C>>> {
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// One document in memory, held by one message at a time.
type Held<C> = Arc<DocumentLock<OpenDocument<C>>>;

/// A document in memory, locked for one message.
type Locked<C> = OwnedMutexGuard<OpenDocument<C>>;

/// The documents one connection has open, as the hub counts them.
/// Takes a document's place out of the hub's map when dropped: the load into it did not end.
struct GivenBack<'a, C> {
    documents: &'a Mutex<HashMap<DocumentId, Held<C>>>,
    document: DocumentId,
}

impl<C> Drop for GivenBack<'_, C> {
    fn drop(&mut self) {
        self.documents
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.document);
        debug!("the load did not end and gave the document's place back");
    }
}

struct Opened<C> {
    /// Kept so that no other connection gets this one's address while it is counted.
    _connection: Arc<C>,
    documents: HashSet<DocumentId>,
}

/// What a hub knows a connection by: where its `Arc` points.
fn address<C>(connection: &Arc<C>) -> usize {
    Arc::as_ptr(connection).addr()
}

/// What a client sent about a document: its number and its update or state vector.
struct Theirs {
    request_id: u64,
    document: DocumentId,
    bytes: EncodedBytes,
}

/// Logs why a message was refused, once: as an error when the gate, the store or the hub's own
/// document failed, since that is not the client's doing and nothing recovered.
fn refused(refusal: &HubError, status: ReplyStatus) {
    let error: &(dyn Error + 'static) = refusal;
    if refusal.is_fault() {
        failed(error, status);
    } else {
        debug!(error, ?status, "the message is refused");
    }
}

fn failed(error: &(dyn Error + 'static), status: ReplyStatus) {
    error!(error, ?status, "the hub could not do what was asked");
}

/// Logs that an update the store has did not reach the other hubs.
fn uncompacted(cause: &HubError) {
    let error: &(dyn Error + 'static) = cause;
    error!(error, "the log could not be compacted");
}

fn unpublished(cause: &AnyError) {
    let error: &(dyn Error + 'static) = cause;
    error!(error, "the update did not reach the bus");
}
