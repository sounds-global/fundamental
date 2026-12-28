//! [`DocumentEvents`]: the events of one client, as the app reads them.

use crate::client::DocumentEvent;
use futures::Stream;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use std::pin::Pin;
use std::task::{Context, Poll};

/// The stream of what happens to the document of one
/// [`DocumentClient`](crate::client::DocumentClient), oldest first; it ends when the client is
/// dropped.
pub struct DocumentEvents(UnboundedReceiver<DocumentEvent>);

impl DocumentEvents {
    /// The end a client sends its events on, and their stream.
    pub(crate) fn channel() -> (UnboundedSender<DocumentEvent>, Self) {
        let (sender, receiver) = unbounded();
        (sender, Self(receiver))
    }

    /// The oldest event that is already there, without waiting for one.
    pub fn next_now(&mut self) -> Option<DocumentEvent> {
        self.0.try_recv().ok()
    }
}

impl Stream for DocumentEvents {
    type Item = DocumentEvent;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<DocumentEvent>> {
        Pin::new(&mut self.0).poll_next(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::DocumentEvents;
    use crate::client::DocumentEvent;
    use futures::StreamExt as _;
    use futures::executor::block_on;

    #[test]
    fn next_now_answers_the_events_already_there_oldest_first() {
        let (sender, mut events) = DocumentEvents::channel();
        sender
            .unbounded_send(DocumentEvent::Refused { snapshot: vec![] })
            .expect("the stream is there");
        sender
            .unbounded_send(DocumentEvent::Closed)
            .expect("the stream is there");

        let read = [events.next_now(), events.next_now()];

        assert_eq!(
            read,
            [
                Some(DocumentEvent::Refused { snapshot: vec![] }),
                Some(DocumentEvent::Closed)
            ]
        );
    }

    #[test]
    fn next_now_answers_nothing_when_no_event_is_there() {
        let (_sender, mut events) = DocumentEvents::channel();

        assert_eq!(events.next_now(), None);
    }

    #[test]
    fn next_now_answers_nothing_once_the_client_is_gone() {
        let (sender, mut events) = DocumentEvents::channel();

        drop(sender);

        assert_eq!(events.next_now(), None);
    }

    #[test]
    fn the_stream_gives_each_event_and_ends_when_the_client_is_gone() {
        let (sender, events) = DocumentEvents::channel();
        sender
            .unbounded_send(DocumentEvent::Closed)
            .expect("the stream is there");

        drop(sender);
        let read: Vec<DocumentEvent> = block_on(events.collect());

        assert_eq!(read, [DocumentEvent::Closed]);
    }
}
