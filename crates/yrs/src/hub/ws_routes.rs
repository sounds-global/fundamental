//! [`DocumentHub::routes`]: a hub mounted on a `WsRouter` of `fundamental_ws`.

use crate::DocumentStore;
use crate::hub::open_document::PRESENCE_PAUSE;
use crate::hub::{
    DocumentBus, DocumentClock, DocumentGate, DocumentHub, DocumentIdentities, DocumentProjection,
    WsConnection,
};
use crate::wire::ClientMessage;
use fundamental_core::AuthenticatedPrincipal;
use fundamental_ws::{ConnectionId, Route, WsContext, WsError, WsResult};
use serde_json::{Error as JsonError, Value, from_value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::spawn;
use tokio::time::interval;
use tracing::{Instrument as _, debug};

/// The actions of a [`ClientMessage`], each a route of its own.
const ACTIONS: [&str; 4] = [
    "document.open",
    "document.update",
    "document.close",
    "document.presence",
];

impl<S, G, K, B, I, X> DocumentHub<S, G, K, WsConnection, B, I, X>
where
    S: DocumentStore,
    G: DocumentGate<Principal = AuthenticatedPrincipal>,
    K: DocumentClock,
    B: DocumentBus,
    I: DocumentIdentities<AuthenticatedPrincipal>,
    X: DocumentProjection<S::UnitOfWork, AuthenticatedPrincipal>,
{
    /// The hub's actions (`document.open`, `document.update`, `document.close`,
    /// `document.presence`) as routes for a `WsRouter`. Who a socket is comes from the [`AuthenticatedPrincipal`] the app's own
    /// login route bound to it; a socket without one is answered `closed`.
    ///
    /// Each socket is one [`WsConnection`] to the hub, and once the socket has ended, whoever
    /// ended it, the hub is told it is [`lost`](Self::lost) and drops what it had open: the
    /// others on its documents are sent that its presence is gone. Every
    /// message is handled on a task of its own, so a socket that ends halfway through one
    /// does not stop the hub between keeping an update and sending it to the others. The
    /// routes also run [`relay`](Self::relay) for as long as the bus is open, and
    /// [`tick`](Self::tick) every 50 milliseconds.
    ///
    /// Call it once for a hub, inside the Tokio runtime that serves the router.
    ///
    /// # Panics
    /// Outside a Tokio runtime.
    #[must_use]
    pub fn routes(self: &Arc<Self>) -> Vec<Route> {
        let hub = Arc::clone(self);
        spawn(async move { while hub.relay().await {} });
        let hub = Arc::clone(self);
        spawn(async move {
            let mut due = interval(PRESENCE_PAUSE);
            loop {
                due.tick().await;
                hub.tick().await;
            }
        });
        let mounted = Arc::new(Mounted {
            hub: Arc::clone(self),
            sockets: Mutex::default(),
        });
        let route = |action| {
            let mounted = Arc::clone(&mounted);
            Route::new(action, move |context, data: Value| {
                Arc::clone(&mounted).handled(action, context, data)
            })
        };
        ACTIONS.into_iter().map(route).collect()
    }
}

/// A hub and the sockets it has heard from, each with the one connection the hub knows it by.
struct Mounted<S, G, K, B, I, X> {
    hub: Arc<DocumentHub<S, G, K, WsConnection, B, I, X>>,
    sockets: Mutex<HashMap<ConnectionId, Arc<WsConnection>>>,
}

impl<S, G, K, B, I, X> Mounted<S, G, K, B, I, X>
where
    S: DocumentStore,
    G: DocumentGate<Principal = AuthenticatedPrincipal>,
    K: DocumentClock,
    B: DocumentBus,
    I: DocumentIdentities<AuthenticatedPrincipal>,
    X: DocumentProjection<S::UnitOfWork, AuthenticatedPrincipal>,
{
    /// Gives the hub the message that `action` and its `data` make, from the socket of
    /// `context`, and waits until the hub has answered.
    async fn handled(
        self: Arc<Self>,
        action: &'static str,
        context: WsContext,
        data: Value,
    ) -> WsResult<()> {
        let message =
            client_message(action, data).map_err(|refusal| WsError::invalid_message(&refusal))?;
        let connection = self.connection(&context);
        let hub = Arc::clone(&self.hub);
        // On a task of its own: this handler is dropped when its socket ends, the task is not.
        spawn(async move { hub.handle(&connection, message).await }.in_current_span())
            .await
            .map_err(|_| WsError::internal("the hub did not finish the message"))
    }

    /// The connection of the socket of `context`: the same one for every message of it. The
    /// first message of a socket starts the wait for its end.
    fn connection(self: &Arc<Self>, context: &WsContext) -> Arc<WsConnection> {
        let mut sockets = self.sockets();
        if let Some(known) = sockets.get(context.connection_id()) {
            return Arc::clone(known);
        }
        let connection = Arc::new(WsConnection::new(context.clone()));
        sockets.insert(context.connection_id().clone(), Arc::clone(&connection));
        spawn(Arc::clone(self).ended(context.clone(), Arc::clone(&connection)));
        connection
    }

    /// Waits for the socket to end, then has the hub leave every document it had open.
    async fn ended(self: Arc<Self>, context: WsContext, connection: Arc<WsConnection>) {
        context.closed().await;
        self.hub.lost(&connection).await;
        self.sockets().remove(context.connection_id());
        debug!(connection_id = %context.connection_id(), "the socket is lost to the hub");
    }

    fn sockets(&self) -> MutexGuard<'_, HashMap<ConnectionId, Arc<WsConnection>>> {
        self.sockets.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The message a route was sent: a route gets only the `data` of its action, so the two are
/// put together again.
fn client_message(action: &str, data: Value) -> Result<ClientMessage, JsonError> {
    from_value(json!({ "action": action, "data": data }))
}

#[cfg(test)]
mod tests {
    use super::client_message;
    use crate::hub::{
        DocumentAccess, DocumentGate, DocumentHubBuilder, HandSetClock, WsConnection,
    };
    use crate::wire::{ClientMessage, EncodedBytes};
    use crate::{DocumentId, MemoryDocumentStore, SharedDocument};
    use fundamental_core::{AnyError, AuthenticatedPrincipal, Identifier as _};
    use fundamental_ws::WsRouter;
    use serde_json::{Value, json, to_value};
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use uuid::Uuid;

    /// Lets everyone who signed in write.
    struct Everyone;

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

    fn each_kind() -> [ClientMessage; 4] {
        let (request_id, document) = (41, DocumentId::from_inner(Uuid::from_u128(7)));
        [
            ClientMessage::Open {
                request_id,
                document,
                state_vector: EncodedBytes::encode(&[0]),
            },
            ClientMessage::Update {
                request_id,
                document,
                update: EncodedBytes::encode(&[1, 2]),
            },
            ClientMessage::Close {
                request_id,
                document,
            },
            ClientMessage::Presence {
                request_id,
                document,
                presence: EncodedBytes::encode(&[1, 3, 0, 2, b'{', b'}']),
            },
        ]
    }

    /// The action and the data a socket sends for `message`.
    fn on_the_wire(message: &ClientMessage) -> (String, Value) {
        let mut envelope = to_value(message).expect("an envelope");
        let action = envelope["action"].as_str().expect("an action").to_owned();
        (action, envelope["data"].take())
    }

    #[tokio::test]
    async fn each_action_of_the_hub_is_a_route_that_builds_its_client_message_from_the_data() {
        let hub =
            DocumentHubBuilder::new(MemoryDocumentStore::new(), Everyone, HandSetClock::new())
                .build::<WsConnection>();
        let router = Arc::new(hub)
            .routes()
            .into_iter()
            .fold(WsRouter::new(), WsRouter::route);
        let routed: BTreeSet<_> = router.actions().collect();

        for message in each_kind() {
            let (action, data) = on_the_wire(&message);
            assert!(routed.contains(action.as_str()), "{action}");
            assert_eq!(client_message(&action, data).expect("a message"), message);
        }
        assert_eq!(routed.len(), 4);
    }

    #[test]
    fn data_that_lacks_a_field_of_its_action_makes_no_message() {
        let data = json!({ "request_id": 41 });

        assert!(client_message("document.close", data).is_err());
    }
}
