//! [`DocumentClient`]: one person's side of a shared document, without any I/O.

use crate::client::{DocumentEvent, DocumentEvents, SaveState};
use crate::wire::{
    ClientMessage, EncodedBytes, EncodedBytesError, ReplyStatus, ServerMessage, ServerPush,
};
use crate::{DocumentError, DocumentId, SharedDocument};
use futures::channel::mpsc::UnboundedSender;
use std::error::Error;
use std::mem::take;
use std::task::{Context, Poll, Waker};
use tracing::{debug, info, instrument, warn};

/// The most bytes a server message's update, state vector or presence holds unless set.
const MAX_MESSAGE_BYTES: usize = 16 << 20;

/// The client core of co-editing: the local document of one person, what the server has not
/// acknowledged of it yet, and the messages to send for it.
///
/// It is a state machine that does no I/O. A transport tells it when it has a connection
/// ([`connected`](Self::connected), [`disconnected`](Self::disconnected)), hands it each
/// message of the hub ([`received`](Self::received)) and sends what
/// [`outgoing`](Self::outgoing) gives. The app hands in what its editor changed
/// ([`change`](Self::change)) and reads what others did from the [`DocumentEvents`].
///
/// A change is in the local document at once. One update is on its way at a time: changes
/// made meanwhile, or while offline, go together as one update once the server answered or the
/// document is open again. When the server refuses an update, every local change it had not
/// acknowledged is dropped and [`DocumentEvent::Refused`] carries the server's document. When
/// the server closes the document, or sends a message that cannot be read, the client is
/// [closed](Self::is_closed) for good.
///
/// # What the editor hands over
///
/// The app hands [`change`](Self::change) every update its editor's document produces (with
/// yrs, each one `Doc::observe_update_v1` reports), also those produced while the editor
/// applies a [`DocumentEvent::Changed`] or starts again from a snapshot, and not only what
/// the person typed. A Yjs document with default options (`cleanup_formatting` on) removes
/// the format marks it finds needless after it applied the changes of others, and those
/// removals are changes of the editor. An editor that keeps them to itself can end up
/// showing other formatting than the local document.
///
/// # Example
/// ```rust
/// use fundamental_core::Identifier;
/// use fundamental_yrs::client::{DocumentClient, SaveState};
/// use fundamental_yrs::wire::{ClientMessage, ReplyStatus, ServerMessage};
/// use fundamental_yrs::{DocumentId, SharedDocument};
/// use uuid::Uuid;
/// use yrs::{Doc, ReadTxn, StateVector, Text, Transact};
///
/// let id = DocumentId::from_inner(Uuid::nil());
/// let (mut client, _events) = DocumentClient::new(id);
/// let mut requests = 0;
/// let mut number = || {
///     requests += 1;
///     requests
/// };
///
/// // What the app's editor wrote is in the local document at once, also while offline.
/// let editor = Doc::new();
/// editor
///     .get_or_insert_text("body")
///     .insert(&mut editor.transact_mut(), 0, "hello");
/// let typed = editor
///     .transact()
///     .encode_state_as_update_v1(&StateVector::default());
/// client.change(&typed)?;
/// assert_eq!(client.state(), SaveState::Offline);
///
/// // With a connection the client opens the document, and the hub answers with its own.
/// client.connected();
/// let Some(ClientMessage::Open { request_id, .. }) = client.outgoing(&mut number) else {
///     panic!("the client opens its document first");
/// };
/// let hub = SharedDocument::new(id);
/// client.received(ServerMessage::opened(
///     request_id,
///     &hub.snapshot(),
///     &hub.state_vector(),
/// ));
///
/// // Then it sends what the hub lacks, and waits for the acknowledgement.
/// let Some(ClientMessage::Update { request_id, .. }) = client.outgoing(&mut number) else {
///     panic!("the client sends what it changed");
/// };
/// assert_eq!(client.state(), SaveState::Waiting);
/// client.received(ServerMessage::answer(request_id, ReplyStatus::Acknowledged));
/// assert_eq!(client.state(), SaveState::AllAcknowledged);
/// # Ok::<(), fundamental_yrs::DocumentError>(())
/// ```
pub struct DocumentClient {
    /// What the hub is known to have: what it acknowledged and what it sent.
    server: SharedDocument,
    /// `server` with every local change.
    local: SharedDocument,
    events: UnboundedSender<DocumentEvent>,
    max_message_bytes: usize,
    link: Link,
    in_flight: Option<InFlight>,
    /// Whether `local` holds a change that is not in `server` and not in flight. A flag, since
    /// a deletion does not move a state vector.
    unsent: bool,
    /// Whether the server refused a change and the app made none since.
    refused: bool,
    /// The hub's state vector of the open's answer, until the first update after it is sent.
    theirs: Option<Vec<u8>>,
    /// The app's presence that waits to be sent.
    presence: Option<Vec<u8>>,
    /// The numbers of the presences whose answers are still to come.
    shown: Vec<u64>,
    /// Whether a close is to be sent, after a server message that could not be read.
    closing: bool,
    /// The state the client keeps once the document was closed for it.
    closed: Option<SaveState>,
    /// The state the app was told last.
    reported: SaveState,
    /// The transport that waits for the app to change or show something.
    waker: Option<Waker>,
}

impl DocumentClient {
    /// A client of `document`, offline, with an empty local document, and the stream of its
    /// events.
    #[must_use]
    pub fn new(document: DocumentId) -> (Self, DocumentEvents) {
        let (events, stream) = DocumentEvents::channel();
        let client = Self {
            server: SharedDocument::new(document),
            local: SharedDocument::new(document),
            events,
            max_message_bytes: MAX_MESSAGE_BYTES,
            link: Link::Offline,
            in_flight: None,
            unsent: false,
            refused: false,
            theirs: None,
            presence: None,
            shown: Vec::new(),
            closing: false,
            closed: None,
            reported: SaveState::Offline,
            waker: None,
        };
        (client, stream)
    }

    /// Sets the most bytes an update, a state vector or a presence from the server may hold,
    /// 16 MiB unless set; a message with more closes the document.
    #[must_use]
    pub fn max_message_bytes(mut self, bytes: usize) -> Self {
        self.max_message_bytes = bytes;
        self
    }

    /// The local document: the server's with every local change applied.
    #[must_use]
    pub fn document(&self) -> &SharedDocument {
        &self.local
    }

    /// Whether the server has every local change.
    ///
    /// [`SaveState::Offline`] until the document is open on a connection, unless a change waits
    /// for an open that is not answered yet, which reads [`SaveState::Waiting`]. A closed
    /// client keeps the state it had, or [`SaveState::Refused`] when a change was lost.
    #[must_use]
    pub fn state(&self) -> SaveState {
        if let Some(state) = self.closed {
            return state;
        }
        match self.link {
            Link::Offline => SaveState::Offline,
            _ if self.refused => SaveState::Refused,
            Link::Opening(_) if !self.unsent => SaveState::Offline,
            Link::Open if self.in_flight.is_none() && !self.unsent => SaveState::AllAcknowledged,
            _ => SaveState::Waiting,
        }
    }

    /// Takes a change the app made, as a Yjs update of its editor: it is in the local document
    /// at once and is kept until the server acknowledged it. On a closed client it is never
    /// sent, and the state reads [`SaveState::Refused`].
    ///
    /// Every update the editor's document produces is handed in, also one produced while the
    /// editor applied the changes of others: see
    /// [what the editor hands over](Self#what-the-editor-hands-over).
    ///
    /// # Errors
    /// As [`SharedDocument::apply_update`], for bytes that are not an update or that cannot
    /// join the document; the update is tried on a copy first, so the local document is
    /// unchanged.
    #[instrument(level = "debug", skip_all, fields(document = %self.local.id(), bytes = update.len()))]
    pub fn change(&mut self, update: &[u8]) -> Result<(), DocumentError> {
        let mut after = self.local.copy()?;
        after.apply_update(update)?;
        self.local = after;
        if self.closed.is_some() {
            never_saved();
            self.closed = Some(SaveState::Refused);
        } else {
            self.unsent = true;
            self.refused = false;
        }
        self.stir();
        self.report();
        Ok(())
    }

    /// Shows the others the app's own presence (a Yjs awareness update): it is sent when the
    /// document is open on a connection and dropped when not. Of several that wait only the
    /// last is sent.
    #[instrument(level = "debug", skip_all, fields(document = %self.local.id(), bytes = presence.len()))]
    pub fn show(&mut self, presence: &[u8]) {
        if self.closed.is_some() || self.link != Link::Open {
            presence_dropped();
            return;
        }
        self.presence = Some(presence.to_vec());
        self.stir();
    }

    /// What a transport waits on between the hub's messages before it asks
    /// [`outgoing`](Self::outgoing) again: ready once the app changed or showed something
    /// after the first poll of this wait, which the caller marks in `waited`.
    pub(crate) fn poll_outgoing(
        &mut self,
        context: &mut Context<'_>,
        waited: &mut bool,
    ) -> Poll<()> {
        if *waited && self.waker.is_none() {
            return Poll::Ready(());
        }
        *waited = true;
        self.waker = Some(context.waker().clone());
        Poll::Pending
    }

    /// Closes the document after a message of the hub that the transport could not read, and
    /// has logged: as a message [`received`](Self::received) cannot read does.
    pub(crate) fn unreadable(&mut self) {
        if self.closed.is_some() {
            after_closing();
            return;
        }
        self.closing = self.link != Link::Offline;
        self.close();
        self.report();
    }

    /// Wakes the transport that waits for something to send.
    fn stir(&mut self) {
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }

    /// Tells the client that the transport has a connection: the client opens the document on
    /// it, unless the document was closed for it.
    #[instrument(level = "debug", skip_all, fields(document = %self.local.id()))]
    pub fn connected(&mut self) {
        if self.closed.is_some() {
            stays_closed();
            return;
        }
        self.unlink(Link::Opening(None));
        self.report();
    }

    /// Tells the client that the transport lost its connection: what was on its way counts as
    /// not sent.
    #[instrument(level = "debug", skip_all, fields(document = %self.local.id()))]
    pub fn disconnected(&mut self) {
        self.unlink(Link::Offline);
        self.closing = false;
        self.report();
    }

    /// Takes a message of the hub. One that cannot be read (bytes over
    /// [`max_message_bytes`](Self::max_message_bytes), bytes that are not what they should be,
    /// an answer to nothing the client asked) closes the document; a push about another
    /// document, and anything after the document was closed, is ignored.
    #[instrument(level = "debug", skip_all, fields(document = %self.local.id()))]
    pub fn received(&mut self, message: ServerMessage) {
        if self.closed.is_some() {
            after_closing();
            return;
        }
        let taken = match message {
            ServerMessage::Answer {
                request_id,
                status,
                update,
                state_vector,
            } => self.answered(request_id, status, update.zip(state_vector)),
            ServerMessage::Push(push) => self.pushed(push),
        };
        if let Err(fault) = taken {
            self.broken(&fault);
        }
        self.report();
    }

    /// The next message to send, numbered with `next_request_id`, which is called only when
    /// there is one: the open first, then the app's presence, then what the server lacks, as
    /// one update at a time.
    #[instrument(level = "debug", skip_all, fields(document = %self.local.id()))]
    pub fn outgoing(&mut self, mut next_request_id: impl FnMut() -> u64) -> Option<ClientMessage> {
        let document = self.local.id();
        let mut message = None;
        if self.closed.is_none() {
            message = self.next(&mut next_request_id);
        }
        if message.is_none() && take(&mut self.closing) {
            let request_id = next_request_id();
            message = Some(ClientMessage::Close {
                request_id,
                document,
            });
        }
        self.report();
        message
    }

    /// Whether the document was closed for this client (access lost, or a server message that
    /// could not be read): it sends nothing more, and the transport need not reconnect for it.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed.is_some()
    }

    /// The next message of a client that is not closed.
    fn next(&mut self, request_id: &mut impl FnMut() -> u64) -> Option<ClientMessage> {
        let document = self.local.id();
        match self.link {
            Link::Offline | Link::Opening(Some(_)) => None,
            Link::Opening(None) => {
                let request_id = request_id();
                self.link = Link::Opening(Some(request_id));
                Some(ClientMessage::Open {
                    request_id,
                    document,
                    state_vector: EncodedBytes::encode(&self.server.state_vector()),
                })
            }
            Link::Open => {
                if let Some(presence) = self.presence.take() {
                    let request_id = request_id();
                    self.shown.push(request_id);
                    return Some(ClientMessage::Presence {
                        request_id,
                        document,
                        presence: EncodedBytes::encode(&presence),
                    });
                }
                self.update(request_id)
            }
        }
    }

    /// Everything the server lacks as one update, when none is in flight and something is
    /// unsent.
    fn update(&mut self, request_id: &mut impl FnMut() -> u64) -> Option<ClientMessage> {
        if self.in_flight.is_some() || !self.unsent {
            return None;
        }
        let since = self
            .theirs
            .take()
            .unwrap_or_else(|| self.server.state_vector());
        let update = match self.local.update_since(&since) {
            Ok(update) => update,
            Err(error) => {
                self.broken(&Fault::Document(error));
                return None;
            }
        };
        let request_id = request_id();
        debug!(request_id, bytes = update.len(), "an update is sent");
        let message = ClientMessage::Update {
            request_id,
            document: self.local.id(),
            update: EncodedBytes::encode(&update),
        };
        self.unsent = false;
        self.in_flight = Some(InFlight { request_id, update });
        Some(message)
    }

    /// Takes the answer to one of the client's own requests.
    fn answered(
        &mut self,
        request_id: u64,
        status: ReplyStatus,
        opened: Option<(EncodedBytes, EncodedBytes)>,
    ) -> Result<(), Fault> {
        let asked = self
            .asked(request_id)
            .ok_or(Fault::Unasked { request_id })?;
        match (asked, status) {
            (_, ReplyStatus::Closed) => self.close(),
            (Asked::Open, ReplyStatus::Acknowledged) => {
                let (update, state_vector) = opened.ok_or(Fault::Shape { request_id })?;
                self.opened(&update, &state_vector)?;
            }
            (Asked::Open, ReplyStatus::Refused) => return Err(Fault::Shape { request_id }),
            (Asked::Update, ReplyStatus::Acknowledged) => self.acknowledged()?,
            (Asked::Update, ReplyStatus::Refused) => self.refuse()?,
            (Asked::Presence, status) => presence_answered(request_id, status),
        }
        Ok(())
    }

    /// Which of the client's requests has this number; a presence is then no longer awaited.
    fn asked(&mut self, request_id: u64) -> Option<Asked> {
        if self.link == Link::Opening(Some(request_id)) {
            return Some(Asked::Open);
        }
        if self
            .in_flight
            .as_ref()
            .is_some_and(|sent| sent.request_id == request_id)
        {
            return Some(Asked::Update);
        }
        let at = self.shown.iter().position(|shown| *shown == request_id)?;
        self.shown.swap_remove(at);
        Some(Asked::Presence)
    }

    /// The open was let in: takes what the hub has and keeps the hub's state vector for the
    /// update that brings the hub what it lacks.
    fn opened(&mut self, update: &EncodedBytes, state_vector: &EncodedBytes) -> Result<(), Fault> {
        let theirs = state_vector.decode(self.max_message_bytes)?;
        let before = self.local.snapshot();
        let update = self.merged(update)?;
        let lacking = self.local.update_since(&theirs)?.len();
        debug!(lacking, unsent = self.unsent, "the document is open");
        self.link = Link::Open;
        self.theirs = self.unsent.then_some(theirs);
        if self.local.snapshot() != before {
            self.emit(DocumentEvent::Changed { update });
        }
        Ok(())
    }

    /// The hub stored the update in flight, so the server's document holds it.
    fn acknowledged(&mut self) -> Result<(), Fault> {
        if let Some(sent) = self.in_flight.take() {
            self.server.apply_update(&sent.update)?;
            debug!(unsent = self.unsent, "the update is acknowledged");
        }
        Ok(())
    }

    /// The hub refused the update in flight: the local document is the server's again.
    fn refuse(&mut self) -> Result<(), Fault> {
        self.local = self.server.copy()?;
        self.in_flight = None;
        info!(
            unsent = self.unsent,
            "the server refused a change; the local document is the server's again"
        );
        self.unsent = false;
        self.refused = true;
        self.emit(DocumentEvent::Refused {
            snapshot: self.local.snapshot(),
        });
        Ok(())
    }

    /// Takes what the hub sent unasked.
    fn pushed(&mut self, push: ServerPush) -> Result<(), Fault> {
        let ours = self.local.id();
        match push {
            ServerPush::Update { document, update } if document == ours => {
                let update = self.merged(&update)?;
                self.emit(DocumentEvent::Changed { update });
            }
            ServerPush::Presence { document, presence } if document == ours => {
                let presence = presence.decode(self.max_message_bytes)?;
                self.emit(DocumentEvent::Presence { presence });
            }
            ServerPush::Closed { document } if document == ours => self.close(),
            other => elsewhere(&other),
        }
        Ok(())
    }

    /// Applies an update of the hub to the server's document and to the local one.
    fn merged(&mut self, update: &EncodedBytes) -> Result<Vec<u8>, Fault> {
        let update = update.decode(self.max_message_bytes)?;
        self.server.apply_update(&update)?;
        self.local.apply_update(&update)?;
        Ok(update)
    }

    /// A server message could not be read: says why once, leaves the document on the hub when
    /// there is a connection to say it on, and closes.
    fn broken(&mut self, fault: &Fault) {
        fault.warn();
        self.closing = self.link != Link::Offline;
        self.close();
    }

    /// The document is closed for this client, for good.
    fn close(&mut self) {
        let lost = self.in_flight.is_some() || self.unsent;
        let state = if lost {
            SaveState::Refused
        } else {
            self.state()
        };
        info!(lost, ?state, "the document is closed for this client");
        self.closed = Some(state);
        self.emit(DocumentEvent::Closed);
    }

    /// Leaves the connection the client was on for `link`: the fate of what was in flight is
    /// unknown, so it counts as unsent, and what was only for that connection is dropped.
    fn unlink(&mut self, link: Link) {
        if self.in_flight.take().is_some() {
            self.unsent = true;
            debug!("the update in flight counts as unsent");
        }
        self.link = link;
        self.theirs = None;
        self.presence = None;
        self.shown.clear();
    }

    /// Tells the app the state when it is not the one it was told last.
    fn report(&mut self) {
        let state = self.state();
        if state == self.reported {
            return;
        }
        debug!(?state, before = ?self.reported, "the save state changed");
        self.reported = state;
        self.emit(DocumentEvent::State(state));
    }

    fn emit(&self, event: DocumentEvent) {
        if self.events.unbounded_send(event).is_err() {
            unheard();
        }
    }
}

/// How far the client is with opening its document on a connection.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Link {
    /// The transport has no connection.
    Offline,
    /// The open is not answered yet; it has the number it was sent with, if it was.
    Opening(Option<u64>),
    /// The hub let the client in.
    Open,
}

/// The update on its way to the hub, kept for the server's document.
struct InFlight {
    request_id: u64,
    update: Vec<u8>,
}

/// Which of the client's requests an answer is for.
enum Asked {
    Open,
    Update,
    Presence,
}

/// Why a server message closes the document.
enum Fault {
    /// Bytes over the limit, or not base64.
    Bytes(EncodedBytesError),
    /// Bytes that are not an update or a state vector, or an update that cannot join.
    Document(DocumentError),
    /// An answer to nothing the client asked.
    Unasked { request_id: u64 },
    /// An answer no hub gives to an open.
    Shape { request_id: u64 },
}

impl Fault {
    fn warn(&self) {
        match self {
            Self::Bytes(error) => unreadable(error),
            Self::Document(error) => unreadable(error),
            Self::Unasked { request_id } => unasked(*request_id),
            Self::Shape { request_id } => misshapen(*request_id),
        }
    }
}

impl From<EncodedBytesError> for Fault {
    fn from(error: EncodedBytesError) -> Self {
        Self::Bytes(error)
    }
}

impl From<DocumentError> for Fault {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

fn unreadable(error: &(dyn Error + 'static)) {
    warn!(
        error,
        "a server message could not be read; the document is closed"
    );
}

fn unasked(request_id: u64) {
    warn!(
        request_id,
        "a server message answers nothing this client asked; the document is closed"
    );
}

fn misshapen(request_id: u64) {
    warn!(
        request_id,
        "a server message is no answer to an open; the document is closed"
    );
}

fn never_saved() {
    debug!("the document is closed; the change is never sent");
}

fn presence_dropped() {
    debug!("the document is not open on a connection; the presence is dropped");
}

fn presence_answered(request_id: u64, status: ReplyStatus) {
    debug!(request_id, ?status, "the presence is answered");
}

fn stays_closed() {
    debug!("the document is closed; it is not opened on the new connection");
}

fn after_closing() {
    debug!("the document is closed; the server message is ignored");
}

fn elsewhere(push: &ServerPush) {
    debug!(
        action = push.action(),
        "a push about another document is ignored"
    );
}

fn unheard() {
    debug!("the app dropped the stream of events; the event is dropped");
}

#[cfg(test)]
mod tests {
    use super::DocumentClient;
    use crate::client::{DocumentEvent, DocumentEvents, SaveState};
    use crate::wire::{ClientMessage, EncodedBytes, ReplyStatus, ServerMessage, ServerPush};
    use crate::{DocumentError, DocumentId, SharedDocument};
    use fundamental_core::{Error as _, Identifier as _};
    use std::iter::from_fn;
    use uuid::Uuid;
    use yrs::updates::decoder::Decode;
    use yrs::{Doc, GetString, ReadTxn, Text, Transact, Update};

    fn id() -> DocumentId {
        DocumentId::from_inner(Uuid::from_u128(7))
    }

    /// Types `words` at the end of `editor`'s text and returns the update it makes.
    fn typed(editor: &Doc, words: &str) -> Vec<u8> {
        let before = editor.transact().state_vector();
        let body = editor.get_or_insert_text("body");
        let end = body.len(&editor.transact());
        body.insert(&mut editor.transact_mut(), end, words);
        editor.transact().encode_state_as_update_v1(&before)
    }

    fn text(document: &SharedDocument) -> String {
        let reader = Doc::new();
        let update = Update::decode_v1(&document.snapshot()).expect("an update");
        reader
            .transact_mut()
            .apply_update(update)
            .expect("the update applies");
        reader
            .get_or_insert_text("body")
            .get_string(&reader.transact())
    }

    /// A hub's document that holds `words` of another writer.
    fn hub_with(words: &str) -> SharedDocument {
        let mut hub = SharedDocument::new(id());
        hub.apply_update(&typed(&Doc::with_client_id(2), words))
            .expect("a writer's update");
        hub
    }

    /// The client's next message, numbered one after `requests`.
    fn sent(client: &mut DocumentClient, requests: &mut u64) -> Option<ClientMessage> {
        client.outgoing(|| {
            *requests += 1;
            *requests
        })
    }

    /// Connects the client and answers its open as a hub holding `hub` does.
    fn open(client: &mut DocumentClient, requests: &mut u64, hub: &SharedDocument) {
        client.connected();
        let Some(ClientMessage::Open {
            request_id,
            state_vector,
            ..
        }) = sent(client, requests)
        else {
            panic!("a connected client opens its document");
        };
        let theirs = state_vector.decode(1024).expect("base64");
        let lacking = hub.update_since(&theirs).expect("a state vector");
        client.received(ServerMessage::opened(
            request_id,
            &lacking,
            &hub.state_vector(),
        ));
    }

    /// A client with its document open on an empty hub, its events so far read, and the number
    /// of its last request.
    fn opened() -> (DocumentClient, DocumentEvents, u64) {
        let (mut client, mut events) = DocumentClient::new(id());
        let mut requests = 0;
        open(&mut client, &mut requests, &SharedDocument::new(id()));
        read(&mut events);
        (client, events, requests)
    }

    /// An opened client that wrote "draft" with its update in flight, and that update.
    fn in_flight() -> (DocumentClient, DocumentEvents, u64, Vec<u8>) {
        let (mut client, mut events, mut requests) = opened();
        client
            .change(&typed(&Doc::with_client_id(1), "draft"))
            .expect("an update");
        let Some(ClientMessage::Update { update, .. }) = sent(&mut client, &mut requests) else {
            panic!("an opened client sends its change");
        };
        read(&mut events);
        (
            client,
            events,
            requests,
            update.decode(1024).expect("base64"),
        )
    }

    fn read(events: &mut DocumentEvents) -> Vec<DocumentEvent> {
        from_fn(|| events.next_now()).collect()
    }

    fn answer(request_id: u64, status: ReplyStatus) -> ServerMessage {
        ServerMessage::answer(request_id, status)
    }

    fn pushed(document: DocumentId, update: &[u8]) -> ServerMessage {
        ServerMessage::Push(ServerPush::Update {
            document,
            update: EncodedBytes::encode(update),
        })
    }

    #[test]
    fn a_new_client_is_offline_with_an_empty_document_and_nothing_to_send() {
        let (mut client, mut events) = DocumentClient::new(id());

        let message = sent(&mut client, &mut 0);

        assert_eq!(
            (
                client.state(),
                client.is_closed(),
                message,
                read(&mut events)
            ),
            (SaveState::Offline, false, None, vec![])
        );
        assert_eq!(text(client.document()), "");
    }

    #[test]
    fn a_change_is_in_the_local_document_at_once_also_while_offline() {
        let (mut client, _events) = DocumentClient::new(id());

        client
            .change(&typed(&Doc::with_client_id(1), "hello"))
            .expect("an update");

        assert_eq!(
            (text(client.document()), client.state()),
            ("hello".to_owned(), SaveState::Offline)
        );
    }

    #[test]
    fn a_change_that_is_not_an_update_is_refused_and_changes_nothing() {
        let (mut client, mut events, mut requests) = opened();

        let error = client.change(b"words").expect_err("not an update");

        assert!(matches!(error, DocumentError::NotAnUpdate { bytes: 5, .. }));
        assert_eq!(error.error_code(), "YRS_001");
        assert_eq!(
            (
                client.state(),
                sent(&mut client, &mut requests),
                read(&mut events)
            ),
            (SaveState::AllAcknowledged, None, vec![])
        );
    }

    #[test]
    fn a_change_on_a_closed_client_is_kept_locally_and_reads_as_refused() {
        let (mut client, _events, mut requests) = opened();
        client.received(ServerMessage::Push(ServerPush::Closed { document: id() }));

        client
            .change(&typed(&Doc::with_client_id(1), "late"))
            .expect("an update");

        assert_eq!(
            (
                text(client.document()),
                client.state(),
                sent(&mut client, &mut requests)
            ),
            ("late".to_owned(), SaveState::Refused, None)
        );
    }

    #[test]
    fn connected_opens_the_document_with_the_servers_state_vector_not_the_local_one() {
        let (mut client, _events) = DocumentClient::new(id());
        client
            .change(&typed(&Doc::with_client_id(1), "offline"))
            .expect("an update");

        client.connected();
        let message = sent(&mut client, &mut 0);

        assert_eq!(
            message,
            Some(ClientMessage::Open {
                request_id: 1,
                document: id(),
                state_vector: EncodedBytes::encode(&SharedDocument::new(id()).state_vector()),
            })
        );
    }

    #[test]
    fn no_update_is_sent_before_the_open_is_answered() {
        let (mut client, _events) = DocumentClient::new(id());
        client
            .change(&typed(&Doc::with_client_id(1), "offline"))
            .expect("an update");
        client.connected();
        let mut requests = 0;
        let _open = sent(&mut client, &mut requests);

        let next = sent(&mut client, &mut requests);

        assert_eq!((next, client.state()), (None, SaveState::Waiting));
    }

    #[test]
    fn a_client_whose_open_is_not_answered_reads_offline_when_it_changed_nothing() {
        let (mut client, _events) = DocumentClient::new(id());

        client.connected();

        assert_eq!(client.state(), SaveState::Offline);
    }

    #[test]
    fn an_opened_client_that_changed_nothing_is_all_acknowledged() {
        let (mut client, mut events) = DocumentClient::new(id());

        open(&mut client, &mut 0, &SharedDocument::new(id()));

        assert_eq!(
            (client.state(), read(&mut events)),
            (
                SaveState::AllAcknowledged,
                vec![DocumentEvent::State(SaveState::AllAcknowledged)]
            )
        );
    }

    #[test]
    fn what_the_hub_holds_at_the_open_is_a_change_for_the_app() {
        let (mut client, mut events) = DocumentClient::new(id());
        let hub = hub_with("theirs");

        open(&mut client, &mut 0, &hub);

        assert_eq!(text(client.document()), "theirs");
        assert_eq!(
            read(&mut events),
            [
                DocumentEvent::Changed {
                    update: hub.snapshot()
                },
                DocumentEvent::State(SaveState::AllAcknowledged)
            ]
        );
    }

    #[test]
    fn an_open_that_brings_nothing_new_is_no_change_for_the_app() {
        let (mut client, mut events, mut requests) = opened();
        client.disconnected();
        read(&mut events);

        open(&mut client, &mut requests, &SharedDocument::new(id()));

        assert_eq!(
            read(&mut events),
            [DocumentEvent::State(SaveState::AllAcknowledged)]
        );
    }

    #[test]
    fn what_was_changed_offline_is_sent_after_the_open_as_what_the_hub_lacks() {
        let (mut client, _events) = DocumentClient::new(id());
        client
            .change(&typed(&Doc::with_client_id(1), "mine "))
            .expect("an update");
        let (mut requests, mut hub) = (0, hub_with("theirs"));
        open(&mut client, &mut requests, &hub);

        let Some(ClientMessage::Update { update, .. }) = sent(&mut client, &mut requests) else {
            panic!("the offline change is sent");
        };
        hub.apply_update(&update.decode(1024).expect("base64"))
            .expect("an update");

        assert_eq!(text(&hub), text(client.document()));
        assert!(text(&hub).contains("mine ") && text(&hub).contains("theirs"));
    }

    #[test]
    fn only_one_update_is_in_flight() {
        let (mut client, _events, mut requests, _update) = in_flight();
        client
            .change(&typed(&Doc::with_client_id(3), "more"))
            .expect("an update");

        let next = sent(&mut client, &mut requests);

        assert_eq!((next, client.state()), (None, SaveState::Waiting));
    }

    #[test]
    fn changes_made_while_an_update_is_in_flight_go_as_one_update_once_it_is_acknowledged() {
        let (mut client, _events, mut requests, first) = in_flight();
        let editor = Doc::with_client_id(3);
        for words in ["one ", "two"] {
            client.change(&typed(&editor, words)).expect("an update");
        }
        client.received(answer(requests, ReplyStatus::Acknowledged));

        let Some(ClientMessage::Update { update, .. }) = sent(&mut client, &mut requests) else {
            panic!("the rest is sent");
        };
        let mut hub = SharedDocument::new(id());
        hub.apply_update(&first).expect("the first update");
        hub.apply_update(&update.decode(1024).expect("base64"))
            .expect("the joined update");

        assert_eq!(
            (text(&hub), sent(&mut client, &mut requests)),
            (text(client.document()), None)
        );
    }

    #[test]
    fn an_acknowledged_update_with_nothing_after_it_is_all_acknowledged() {
        let (mut client, mut events, mut requests, _update) = in_flight();

        client.received(answer(requests, ReplyStatus::Acknowledged));

        assert_eq!(
            (
                client.state(),
                read(&mut events),
                sent(&mut client, &mut requests)
            ),
            (
                SaveState::AllAcknowledged,
                vec![DocumentEvent::State(SaveState::AllAcknowledged)],
                None
            )
        );
    }

    #[test]
    fn a_refused_update_drops_every_unacknowledged_change_and_hands_the_app_the_servers_document() {
        let (mut client, mut events, requests, _update) = in_flight();
        client
            .change(&typed(&Doc::with_client_id(3), "more"))
            .expect("an update");

        client.received(answer(requests, ReplyStatus::Refused));

        assert_eq!(text(client.document()), "");
        assert_eq!(
            read(&mut events),
            [
                DocumentEvent::Refused {
                    snapshot: SharedDocument::new(id()).snapshot()
                },
                DocumentEvent::State(SaveState::Refused)
            ]
        );
    }

    #[test]
    fn after_a_refusal_the_document_stays_open_and_the_next_change_is_sent() {
        let (mut client, _events, mut requests, _update) = in_flight();
        client.received(answer(requests, ReplyStatus::Refused));
        let nothing = sent(&mut client, &mut requests);

        client
            .change(&typed(&Doc::with_client_id(3), "again"))
            .expect("an update");
        let next = sent(&mut client, &mut requests);

        assert_eq!((nothing, client.is_closed()), (None, false));
        assert!(matches!(next, Some(ClientMessage::Update { .. })));
        assert_eq!(client.state(), SaveState::Waiting);
    }

    #[test]
    fn an_update_answered_closed_closes_the_client_and_reads_as_refused() {
        let (mut client, mut events, mut requests, _update) = in_flight();

        client.received(answer(requests, ReplyStatus::Closed));

        assert_eq!(
            (client.is_closed(), client.state(), read(&mut events)),
            (
                true,
                SaveState::Refused,
                vec![
                    DocumentEvent::Closed,
                    DocumentEvent::State(SaveState::Refused)
                ]
            )
        );
        assert_eq!(sent(&mut client, &mut requests), None);
    }

    #[test]
    fn an_open_answered_closed_closes_the_client() {
        let (mut client, mut events) = DocumentClient::new(id());
        client.connected();
        let _open = sent(&mut client, &mut 0);

        client.received(answer(1, ReplyStatus::Closed));

        assert_eq!(
            (client.is_closed(), client.state(), read(&mut events)),
            (true, SaveState::Offline, vec![DocumentEvent::Closed])
        );
    }

    #[test]
    fn a_closed_push_with_nothing_unsaved_leaves_the_state_as_it_was() {
        let (mut client, mut events, _requests) = opened();

        client.received(ServerMessage::Push(ServerPush::Closed { document: id() }));
        client.disconnected();

        assert_eq!(
            (client.is_closed(), client.state(), read(&mut events)),
            (
                true,
                SaveState::AllAcknowledged,
                vec![DocumentEvent::Closed]
            )
        );
    }

    #[test]
    fn a_closed_client_opens_nothing_on_a_new_connection() {
        let (mut client, _events, mut requests) = opened();
        client.received(ServerMessage::Push(ServerPush::Closed { document: id() }));
        client.disconnected();

        client.connected();

        assert_eq!(sent(&mut client, &mut requests), None);
    }

    #[test]
    fn a_message_after_the_document_was_closed_is_ignored() {
        let (mut client, mut events, _requests) = opened();
        client.received(ServerMessage::Push(ServerPush::Closed { document: id() }));
        read(&mut events);

        client.received(pushed(id(), &hub_with("late").snapshot()));

        assert_eq!(
            (text(client.document()), read(&mut events)),
            (String::new(), vec![])
        );
    }

    #[test]
    fn an_answer_to_nothing_the_client_asked_closes_and_leaves_the_document() {
        let (mut client, mut events, mut requests) = opened();

        client.received(answer(99, ReplyStatus::Acknowledged));

        assert_eq!(
            (client.is_closed(), read(&mut events)),
            (true, vec![DocumentEvent::Closed])
        );
        assert_eq!(
            [
                sent(&mut client, &mut requests),
                sent(&mut client, &mut requests)
            ],
            [
                Some(ClientMessage::Close {
                    request_id: 2,
                    document: id()
                }),
                None
            ]
        );
    }

    #[test]
    fn an_open_acknowledged_without_the_hubs_document_closes() {
        let (mut client, _events) = DocumentClient::new(id());
        client.connected();
        let _open = sent(&mut client, &mut 0);

        client.received(answer(1, ReplyStatus::Acknowledged));

        assert!(client.is_closed());
    }

    #[test]
    fn an_open_answered_refused_closes() {
        let (mut client, _events) = DocumentClient::new(id());
        client.connected();
        let _open = sent(&mut client, &mut 0);

        client.received(answer(1, ReplyStatus::Refused));

        assert!(client.is_closed());
    }

    #[test]
    fn an_open_answered_with_bytes_that_are_not_a_state_vector_closes() {
        let (mut client, _events) = DocumentClient::new(id());
        client.connected();
        let _open = sent(&mut client, &mut 0);

        client.received(ServerMessage::opened(
            1,
            &SharedDocument::new(id()).snapshot(),
            &[255],
        ));

        assert!(client.is_closed());
    }

    #[test]
    fn a_message_that_cannot_be_read_while_offline_closes_without_a_close_to_send() {
        let (mut client, _events) = DocumentClient::new(id());

        client.received(pushed(id(), b"words"));
        client.connected();

        assert_eq!(
            (client.is_closed(), sent(&mut client, &mut 0)),
            (true, None)
        );
    }

    #[test]
    fn an_update_of_others_is_merged_and_handed_to_the_app() {
        let (mut client, mut events, _requests) = opened();
        let update = hub_with("theirs").snapshot();

        client.received(pushed(id(), &update));

        assert_eq!(text(client.document()), "theirs");
        assert_eq!(read(&mut events), [DocumentEvent::Changed { update }]);
    }

    #[test]
    fn an_update_of_others_leaves_a_local_change_waiting() {
        let (mut client, _events, _requests, _update) = in_flight();

        client.received(pushed(id(), &hub_with(" theirs").snapshot()));

        assert_eq!(client.state(), SaveState::Waiting);
        assert!(text(client.document()).contains("draft"));
    }

    #[test]
    fn a_push_about_another_document_is_ignored() {
        let (mut client, mut events, _requests) = opened();
        let other = DocumentId::from_inner(Uuid::from_u128(8));

        client.received(pushed(other, &hub_with("theirs").snapshot()));
        client.received(ServerMessage::Push(ServerPush::Closed { document: other }));

        assert_eq!(
            (
                text(client.document()),
                client.is_closed(),
                read(&mut events)
            ),
            (String::new(), false, vec![])
        );
    }

    #[test]
    fn the_presence_of_others_is_handed_to_the_app_as_sent() {
        let (mut client, mut events, _requests) = opened();

        client.received(ServerMessage::Push(ServerPush::Presence {
            document: id(),
            presence: EncodedBytes::encode(&[1, 2, 3]),
        }));

        assert_eq!(
            read(&mut events),
            [DocumentEvent::Presence {
                presence: vec![1, 2, 3]
            }]
        );
    }

    #[test]
    fn a_presence_shown_while_offline_is_dropped() {
        let (mut client, _events) = DocumentClient::new(id());

        client.show(&[1]);
        let mut requests = 0;
        open(&mut client, &mut requests, &SharedDocument::new(id()));

        assert_eq!(sent(&mut client, &mut requests), None);
    }

    #[test]
    fn of_the_presences_shown_on_an_open_document_the_last_is_sent() {
        let (mut client, _events, mut requests) = opened();

        client.show(&[1]);
        client.show(&[2]);

        assert_eq!(
            [
                sent(&mut client, &mut requests),
                sent(&mut client, &mut requests)
            ],
            [
                Some(ClientMessage::Presence {
                    request_id: 2,
                    document: id(),
                    presence: EncodedBytes::encode(&[2]),
                }),
                None
            ]
        );
    }

    #[test]
    fn a_presence_that_is_acknowledged_or_refused_changes_nothing() {
        let (mut client, mut events, mut requests) = opened();
        for (presence, status) in [(1, ReplyStatus::Acknowledged), (2, ReplyStatus::Refused)] {
            client.show(&[presence]);
            let _presence = sent(&mut client, &mut requests);

            client.received(answer(requests, status));
        }

        assert_eq!(
            (client.state(), client.is_closed(), read(&mut events)),
            (SaveState::AllAcknowledged, false, vec![])
        );
    }

    #[test]
    fn a_presence_answered_closed_closes_the_client() {
        let (mut client, mut events, mut requests) = opened();
        client.show(&[1]);
        let _presence = sent(&mut client, &mut requests);

        client.received(answer(requests, ReplyStatus::Closed));

        assert_eq!(
            (client.is_closed(), read(&mut events)),
            (true, vec![DocumentEvent::Closed])
        );
    }

    #[test]
    fn a_lost_connection_reads_offline_and_sends_nothing() {
        let (mut client, mut events, mut requests, _update) = in_flight();

        client.disconnected();

        assert_eq!(
            (
                client.state(),
                read(&mut events),
                sent(&mut client, &mut requests)
            ),
            (
                SaveState::Offline,
                vec![DocumentEvent::State(SaveState::Offline)],
                None
            )
        );
    }

    #[test]
    fn an_update_in_flight_when_the_connection_was_lost_is_sent_again_after_the_open() {
        let (mut client, _events, mut requests, _update) = in_flight();
        client.disconnected();
        let mut hub = SharedDocument::new(id());

        open(&mut client, &mut requests, &hub);
        let Some(ClientMessage::Update { update, .. }) = sent(&mut client, &mut requests) else {
            panic!("what was in flight is sent again");
        };
        hub.apply_update(&update.decode(1024).expect("base64"))
            .expect("an update");

        assert_eq!(text(&hub), "draft");
    }

    #[test]
    fn an_answer_to_a_request_of_the_connection_before_closes() {
        let (mut client, _events, mut requests, _update) = in_flight();
        let before = requests;
        client.disconnected();
        open(&mut client, &mut requests, &SharedDocument::new(id()));

        client.received(answer(before, ReplyStatus::Acknowledged));

        assert!(client.is_closed());
    }

    #[test]
    fn outgoing_asks_for_no_number_when_there_is_nothing_to_send() {
        let (mut client, _events, mut requests) = opened();

        let message = sent(&mut client, &mut requests);

        assert_eq!((message, requests), (None, 1));
    }

    #[test]
    fn a_server_update_of_exactly_the_most_bytes_is_taken() {
        let update = hub_with("theirs").snapshot();
        let (client, _events) = DocumentClient::new(id());
        let mut client = client.max_message_bytes(update.len());

        client.received(pushed(id(), &update));

        assert_eq!(
            (text(client.document()), client.is_closed()),
            ("theirs".to_owned(), false)
        );
    }

    #[test]
    fn a_client_goes_on_when_the_app_dropped_its_events() {
        let (mut client, events) = DocumentClient::new(id());
        drop(events);

        open(&mut client, &mut 0, &hub_with("theirs"));

        assert_eq!(
            (text(client.document()), client.state()),
            ("theirs".to_owned(), SaveState::AllAcknowledged)
        );
    }
}
