//! A document a hub holds in memory, and the connections that have it open.

use crate::hub::presence::Presence;
use crate::hub::{CompactionPolicy, DocumentConnection, PresenceIdentity};
use crate::wire::{EncodedBytes, ServerMessage, ServerPush};
use crate::{DocumentId, SharedDocument};
use std::mem::take;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{debug, info};

/// The least time between two presences of one connection that its subscribers are sent.
pub(crate) const PRESENCE_PAUSE: Duration = Duration::from_millis(50);

/// How long after a connection's last sign of life the others still see its presence.
pub(crate) const PRESENCE_TIMEOUT: Duration = Duration::from_secs(30);

/// One document as a hub holds it while somebody has it open. A connection is told apart from
/// another by the `Arc` it is held in, not by what it holds.
pub(crate) struct OpenDocument<C> {
    document: SharedDocument,
    subscribers: Vec<Subscriber<C>>,
    /// How many updates the log took since its last snapshot, as far as this hub knows, and
    /// how many bytes they hold.
    logged: (usize, usize),
}

impl<C: DocumentConnection> OpenDocument<C> {
    pub(crate) fn new(document: SharedDocument) -> Self {
        Self {
            document,
            subscribers: Vec::new(),
            logged: (0, 0),
        }
    }

    /// Counts an update of `bytes` bytes that the log took.
    pub(crate) fn logged(&mut self, bytes: usize) {
        self.logged.0 += 1;
        self.logged.1 += bytes;
    }

    /// Whether the log grew past `policy` since its last snapshot; when it did, the count
    /// starts again, since the caller compacts it.
    pub(crate) fn is_due(&mut self, policy: CompactionPolicy) -> bool {
        let due = policy.is_due(self.logged.0, self.logged.1);
        if due {
            self.logged = (0, 0);
        }
        due
    }

    pub(crate) fn document(&self) -> &SharedDocument {
        &self.document
    }

    /// Makes `document` the hub's document: the copy that took an update whole.
    pub(crate) fn replace(&mut self, document: SharedDocument) {
        self.document = document;
    }

    /// Subscribes `connection`; one that opens again keeps one subscription and its presence,
    /// with the new answer of the gate.
    pub(crate) fn subscribe(&mut self, connection: &Arc<C>, writes: bool) {
        if let Some(known) = self.known(connection) {
            known.writes = writes;
            return;
        }
        self.subscribers.push(Subscriber {
            connection: Arc::clone(connection),
            writes,
            showing: None,
        });
    }

    /// Whether `connection` may write, or `None` when it has not opened the document.
    pub(crate) fn writes(&self, connection: &Arc<C>) -> Option<bool> {
        self.subscribers
            .iter()
            .find(|subscriber| Arc::ptr_eq(&subscriber.connection, connection))
            .map(|subscriber| subscriber.writes)
    }

    /// Ends the subscription of `connection`, and says whether it had one.
    pub(crate) fn unsubscribe(&mut self, connection: &Arc<C>) -> bool {
        let own = |subscriber: &Subscriber<C>| Arc::ptr_eq(&subscriber.connection, connection);
        let Some(at) = self.subscribers.iter().position(own) else {
            return false;
        };
        let left = self.subscribers.remove(at);
        self.farewell(left);
        true
    }

    /// Takes writing away from `connection`, which stays subscribed.
    pub(crate) fn read_only(&mut self, connection: &Arc<C>) {
        if let Some(known) = self.known(connection) {
            known.writes = false;
        }
    }

    /// Every connection that has the document open.
    pub(crate) fn connections(&self) -> Vec<Arc<C>> {
        let connection = |subscriber: &Subscriber<C>| Arc::clone(&subscriber.connection);
        self.subscribers.iter().map(connection).collect()
    }

    /// Whether no connection has the document open, so nothing keeps it in memory.
    pub(crate) fn is_unused(&self) -> bool {
        self.subscribers.is_empty()
    }

    /// Sends `message` to every subscriber but `sender`; one that does not take it is ended
    /// and loses its subscription, so it holds up nobody.
    pub(crate) fn push_to_others(&mut self, sender: &Arc<C>, message: &ServerMessage) {
        self.push_unless(message, |subscriber| {
            Arc::ptr_eq(&subscriber.connection, sender)
        });
    }

    /// Sends `message` to every subscriber, as [`push_to_others`](Self::push_to_others) does
    /// for what no connection of this hub sent.
    pub(crate) fn push_to_all(&mut self, message: &ServerMessage) {
        self.push_unless(message, |_| false);
    }

    /// Sends `message` to every subscriber but those `spared`. One that does not take it is
    /// no longer a subscriber, and the others are told it left.
    fn push_unless(&mut self, message: &ServerMessage, spared: impl Fn(&Subscriber<C>) -> bool) {
        let (kept, dropped): (Vec<_>, Vec<_>) = take(&mut self.subscribers)
            .into_iter()
            .partition(|known| spared(known) || deliver(&*known.connection, message.clone()));
        self.subscribers = kept;
        for left in dropped {
            self.farewell(left);
        }
    }

    /// Takes the presence of `left`, who is no longer a subscriber, away for those who are.
    /// What it showed and the hub still held is dropped with it.
    fn farewell(&mut self, left: Subscriber<C>) {
        let Some(showing) = left.showing.filter(Showing::is_seen) else {
            return;
        };
        debug!("the presence of a connection that left is taken away");
        self.push_to_all(&presence_of(
            self.document.id(),
            &[&showing.presence.gone()],
        ));
    }

    fn known(&mut self, connection: &Arc<C>) -> Option<&mut Subscriber<C>> {
        self.subscribers
            .iter_mut()
            .find(|subscriber| Arc::ptr_eq(&subscriber.connection, connection))
    }

    /// The identity `connection` is shown under, once it has shown where it is.
    pub(crate) fn identity(&self, connection: &Arc<C>) -> Option<&PresenceIdentity> {
        self.subscribers
            .iter()
            .find(|subscriber| Arc::ptr_eq(&subscriber.connection, connection))
            .and_then(|subscriber| subscriber.showing.as_ref())
            .map(|showing| &showing.identity)
    }

    /// Keeps `presence` as where `connection` is, under `identity`, and sends it to the
    /// others, unless they were sent the connection's presence less than
    /// [`PRESENCE_PAUSE`] before `now`: then it waits for [`show_held`](Self::show_held), and
    /// takes the place of one that waited. Answers `false`, and keeps nothing, for a presence
    /// of a Yjs client another subscriber is shown as or of another than the connection
    /// showed before, and for a connection that is not subscribed.
    pub(crate) fn show(
        &mut self,
        connection: &Arc<C>,
        identity: PresenceIdentity,
        presence: Presence,
        now: Instant,
    ) -> bool {
        let own = |subscriber: &Subscriber<C>| Arc::ptr_eq(&subscriber.connection, connection);
        let client = presence.client();
        let of_another = self.subscribers.iter().any(|subscriber| {
            let showing = subscriber.showing.as_ref();
            showing.is_some_and(|showing| (showing.presence.client() == client) != own(subscriber))
        });
        let push = presence_of(self.document.id(), &[&presence]);
        let Some(subscriber) = self.subscribers.iter_mut().find(|known| own(known)) else {
            return false;
        };
        if of_another {
            return false;
        }
        let sent = subscriber.showing.as_ref().map(|showing| showing.sent);
        let held = sent.is_some_and(|sent| now.duration_since(sent) < PRESENCE_PAUSE);
        subscriber.showing = Some(Showing {
            identity,
            presence,
            sent: sent.filter(|_| held).unwrap_or(now),
            held,
            heard: now,
        });
        debug!(held, "the connection's presence is kept");
        if !held {
            self.push_to_others(connection, &push);
        }
        true
    }

    /// Notes a sign of life of `connection` at `now`: the others see its presence for another
    /// [`PRESENCE_TIMEOUT`].
    pub(crate) fn heard(&mut self, connection: &Arc<C>, now: Instant) {
        let known = self.known(connection);
        if let Some(showing) = known.and_then(|known| known.showing.as_mut()) {
            showing.heard = now;
        }
    }

    /// Takes away the presence of every connection that gave no sign of life for
    /// [`PRESENCE_TIMEOUT`] before `now`, with what it still held. The connection stays
    /// subscribed and keeps its Yjs client.
    pub(crate) fn end_silent(&mut self, now: Instant) {
        let document = self.document.id();
        let silent: Vec<_> = self
            .subscribers
            .iter_mut()
            .filter_map(|subscriber| {
                let showing = subscriber.showing.as_mut()?;
                if !showing.is_seen() || now.duration_since(showing.heard) < PRESENCE_TIMEOUT {
                    return None;
                }
                (showing.presence, showing.held) = (showing.presence.gone(), false);
                let push = presence_of(document, &[&showing.presence]);
                Some((Arc::clone(&subscriber.connection), push))
            })
            .collect();
        for (connection, push) in silent {
            debug!("the presence of a silent connection is taken away");
            self.push_to_others(&connection, &push);
        }
    }

    /// Sends every presence that waited and whose connection's last one was sent at least
    /// [`PRESENCE_PAUSE`] before `now`: the last the connection showed.
    pub(crate) fn show_held(&mut self, now: Instant) {
        let document = self.document.id();
        let due: Vec<_> = self
            .subscribers
            .iter_mut()
            .filter_map(|subscriber| {
                let showing = subscriber.showing.as_mut()?;
                if !showing.held || now.duration_since(showing.sent) < PRESENCE_PAUSE {
                    return None;
                }
                (showing.held, showing.sent) = (false, now);
                let push = presence_of(document, &[&showing.presence]);
                Some((Arc::clone(&subscriber.connection), push))
            })
            .collect();
        for (sender, push) in due {
            debug!("a presence that waited is sent");
            self.push_to_others(&sender, &push);
        }
    }

    /// Everyone who is on the document but `newcomer`, as one push, when anyone is.
    pub(crate) fn present(&self, newcomer: &Arc<C>) -> Option<ServerMessage> {
        let there: Vec<_> = self
            .subscribers
            .iter()
            .filter(|subscriber| !Arc::ptr_eq(&subscriber.connection, newcomer))
            .filter_map(|subscriber| subscriber.showing.as_ref())
            .map(|showing| &showing.presence)
            .filter(|presence| !presence.is_gone())
            .collect();
        (!there.is_empty()).then(|| presence_of(self.document.id(), &there))
    }
}

/// A connection that has the document open.
struct Subscriber<C> {
    connection: Arc<C>,
    writes: bool,
    /// Where the connection is, once it has said so.
    showing: Option<Showing>,
}

/// Where a subscriber is, and what the others were sent of it.
struct Showing {
    identity: PresenceIdentity,
    presence: Presence,
    /// When the others were last sent the subscriber's presence.
    sent: Instant,
    /// Whether `presence` still waits to be sent.
    held: bool,
    /// The subscriber's last sign of life.
    heard: Instant,
}

impl Showing {
    /// Whether the others see something of the subscriber, or would once what waits is sent.
    fn is_seen(&self) -> bool {
        self.held || !self.presence.is_gone()
    }
}

/// The push that shows `shown` to a subscriber of `document`.
fn presence_of(document: DocumentId, shown: &[&Presence]) -> ServerMessage {
    ServerMessage::Push(ServerPush::Presence {
        document,
        presence: EncodedBytes::encode(&Presence::encoded(shown)),
    })
}

/// Sends `message` and says whether the connection took it; one that did not is ended, and
/// may connect and open again.
pub(crate) fn deliver<C: DocumentConnection>(connection: &C, message: ServerMessage) -> bool {
    let Err(refusal) = connection.send(message) else {
        return true;
    };
    info!(refusal = %refusal, "the connection took no message and is ended");
    connection.disconnect();
    false
}

#[cfg(test)]
mod tests {
    use super::{OpenDocument, deliver};
    use crate::hub::MemoryConnection;
    use crate::wire::{ReplyStatus, ServerMessage};
    use crate::{DocumentId, SharedDocument};
    use fundamental_core::Identifier as _;
    use std::sync::Arc;
    use uuid::Uuid;

    type Connection = MemoryConnection<&'static str>;

    fn open() -> OpenDocument<Connection> {
        OpenDocument::new(SharedDocument::new(DocumentId::from_inner(
            Uuid::from_u128(7),
        )))
    }

    fn connection(capacity: usize) -> Arc<Connection> {
        Arc::new(MemoryConnection::new(Some("ada"), capacity))
    }

    fn message() -> ServerMessage {
        ServerMessage::answer(1, ReplyStatus::Acknowledged)
    }

    #[test]
    fn a_connection_that_opens_again_keeps_one_subscription_with_the_new_access() {
        let (mut open, ada, other) = (open(), connection(4), connection(4));
        open.subscribe(&ada, true);

        open.subscribe(&ada, false);
        open.push_to_others(&other, &message());

        assert_eq!(open.writes(&ada), Some(false));
        assert_eq!(ada.received(), Some(message()));
        assert_eq!(ada.received(), None);
    }

    #[test]
    fn a_clone_of_a_connection_in_another_arc_is_another_subscriber() {
        let (mut open, ada) = (open(), connection(4));
        open.subscribe(&ada, true);

        assert_eq!(open.writes(&Arc::new(Connection::clone(&ada))), None);
    }

    #[test]
    fn a_push_goes_to_everyone_but_its_sender() {
        let (mut open, ada, grace) = (open(), connection(4), connection(4));
        open.subscribe(&ada, true);
        open.subscribe(&grace, true);

        open.push_to_others(&ada, &message());

        assert_eq!(ada.received(), None);
        assert_eq!(grace.received(), Some(message()));
    }

    #[test]
    fn a_push_to_all_goes_to_every_subscriber_and_drops_one_that_takes_nothing() {
        let (mut open, ada, slow) = (open(), connection(4), connection(0));
        open.subscribe(&ada, true);
        open.subscribe(&slow, true);

        open.push_to_all(&message());

        assert_eq!(ada.received(), Some(message()));
        assert_eq!(open.writes(&slow), None);
    }

    #[test]
    fn a_subscriber_whose_queue_is_full_is_ended_and_unsubscribed() {
        let (mut open, ada, slow) = (open(), connection(4), connection(0));
        open.subscribe(&slow, true);

        open.push_to_others(&ada, &message());

        assert!(!slow.is_connected());
        assert_eq!(open.writes(&slow), None);
    }

    #[test]
    fn unsubscribing_says_whether_the_connection_had_the_document_open() {
        let (mut open, ada) = (open(), connection(4));
        open.subscribe(&ada, true);

        assert!(open.unsubscribe(&ada));
        assert!(!open.unsubscribe(&ada));
    }

    #[test]
    fn a_document_is_unused_once_its_last_subscriber_left() {
        let (mut open, ada) = (open(), connection(4));
        let at_first = open.is_unused();
        open.subscribe(&ada, true);
        let while_open = open.is_unused();

        open.unsubscribe(&ada);

        assert_eq!(
            (at_first, while_open, open.is_unused()),
            (true, false, true)
        );
    }

    #[test]
    fn a_connection_that_takes_no_message_is_ended() {
        let ada = connection(1);

        assert!(deliver(&*ada, message()));
        assert!(!deliver(&*ada, message()));
        assert!(!ada.is_connected());
    }
}
