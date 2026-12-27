//! A document a hub holds in memory, and the connections that have it open.

use crate::hub::presence::Presence;
use crate::hub::{DocumentConnection, PresenceIdentity};
use crate::wire::{EncodedBytes, ServerMessage, ServerPush};
use crate::{DocumentId, SharedDocument};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{debug, info};

/// The least time between two presences of one connection that its subscribers are sent.
pub(crate) const PRESENCE_PAUSE: Duration = Duration::from_millis(50);

/// One document as a hub holds it while somebody has it open. A connection is told apart from
/// another by the `Arc` it is held in, not by what it holds.
pub(crate) struct OpenDocument<C> {
    document: SharedDocument,
    subscribers: Vec<Subscriber<C>>,
}

impl<C: DocumentConnection> OpenDocument<C> {
    pub(crate) fn new(document: SharedDocument) -> Self {
        Self {
            document,
            subscribers: Vec::new(),
        }
    }

    pub(crate) fn document(&self) -> &SharedDocument {
        &self.document
    }

    /// Makes `document` the hub's document: the copy that took an update whole.
    pub(crate) fn replace(&mut self, document: SharedDocument) {
        self.document = document;
    }

    /// Subscribes `connection`; one that opens again keeps one subscription, with the new
    /// answer of the gate.
    pub(crate) fn subscribe(&mut self, connection: &Arc<C>, writes: bool) {
        self.unsubscribe(connection);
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
        let before = self.subscribers.len();
        self.subscribers
            .retain(|subscriber| !Arc::ptr_eq(&subscriber.connection, connection));
        self.subscribers.len() < before
    }

    /// Whether no connection has the document open, so nothing keeps it in memory.
    pub(crate) fn is_unused(&self) -> bool {
        self.subscribers.is_empty()
    }

    /// Sends `message` to every subscriber but `sender`; one that does not take it is ended
    /// and loses its subscription, so it holds up nobody.
    pub(crate) fn push_to_others(&mut self, sender: &Arc<C>, message: &ServerMessage) {
        self.subscribers.retain(|subscriber| {
            Arc::ptr_eq(&subscriber.connection, sender)
                || deliver(&*subscriber.connection, message.clone())
        });
    }

    /// Sends `message` to every subscriber, as [`push_to_others`](Self::push_to_others) does
    /// for what no connection of this hub sent.
    pub(crate) fn push_to_all(&mut self, message: &ServerMessage) {
        self.subscribers
            .retain(|subscriber| deliver(&*subscriber.connection, message.clone()));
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
        });
        debug!(held, "the connection's presence is kept");
        if !held {
            self.push_to_others(connection, &push);
        }
        true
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
