//! A hub mounted on a real `WsServer`: each socket is one connection to the hub, a socket that
//! ends is lost to it and gone for the others, and a handler dropped with its socket does not
//! stop the hub halfway.

mod support;

use fundamental_core::{AnyError, AuthenticatedPrincipal, UserId};
use fundamental_ws::test_support::{Socket, connect, next_text, serve, until};
use fundamental_ws::{
    CloseReason, Route, WsConfig, WsContext, WsListener, WsResult, WsRouter, WsStats,
};
use fundamental_yrs::hub::{
    DocumentAccess, DocumentGate, DocumentHub, DocumentHubBuilder, HandSetClock, WsConnection,
};
use fundamental_yrs::wire::{ClientMessage, EncodedBytes, ReplyStatus, ServerMessage, ServerPush};
use fundamental_yrs::{DocumentId, SharedDocument};
use futures::SinkExt as _;
use serde::Deserialize;
use serde_json::{from_value, json, to_string};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{Client, CountingStore, document, empty_state_vector, text_of};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::Message;

/// How long a test waits for what the server is bound to do.
const PATIENCE: Duration = Duration::from_secs(20);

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

#[derive(Deserialize)]
struct Login {
    user: String,
}

/// The contexts of the sockets that signed in, by user: a test ends a socket through its own.
type SignedIn = Arc<Mutex<HashMap<String, WsContext>>>;

/// Binds `user` as the principal of the socket: a stand-in for a verified login.
async fn login(signed_in: SignedIn, context: WsContext, login: Login) -> WsResult<()> {
    let principal = AuthenticatedPrincipal {
        user_id: UserId::new(login.user.clone()),
        device_id: None,
        scopes: Vec::new(),
        expires_at: 0,
    };
    context.bind_principal(&login.user, principal)?;
    signed_in
        .lock()
        .expect("the contexts")
        .insert(login.user, context.clone());
    context.send(json!({ "authenticated": true })).await
}

/// A hub on a real server, with what a test reads of them.
struct Served {
    listener: WsListener,
    stats: Arc<WsStats>,
    store: CountingStore,
    signed_in: SignedIn,
}

/// Serves a hub's routes and a login under `config`.
async fn served(config: WsConfig) -> Served {
    let store = CountingStore::default();
    let hub: Arc<DocumentHub<_, _, _, WsConnection>> =
        Arc::new(DocumentHubBuilder::new(store.clone(), Everyone, HandSetClock::new()).build());
    let signed_in = SignedIn::default();
    let contexts = Arc::clone(&signed_in);
    let router = hub
        .routes()
        .into_iter()
        .fold(WsRouter::new(), WsRouter::route)
        .route(Route::new("login", move |context, data| {
            login(Arc::clone(&contexts), context, data)
        }));
    let (listener, stats) = serve(config, router).await;
    Served {
        listener,
        stats,
        store,
        signed_in,
    }
}

fn config() -> WsConfig {
    WsConfig::new("127.0.0.1:0".parse().expect("an address"))
}

impl Served {
    /// A socket of `user`, signed in.
    async fn socket(&self, user: &str) -> Socket {
        let mut socket = connect(&self.listener).await;
        let frame = json!({ "action": "login", "data": { "user": user } }).to_string();
        socket.send(Message::text(frame)).await.expect("sent");
        assert_eq!(next_text(&mut socket).await["authenticated"], true);
        socket
    }

    /// Waits until the hub holds document `number` for nobody: `visitor` opens and closes it
    /// until an open loads it from the store again, which it does only once nobody else has
    /// it open.
    async fn document_left_memory(&self, visitor: &mut Socket, number: u128) {
        let loads = self.store.loads();
        let left = async {
            while self.store.loads() == loads {
                sleep(Duration::from_millis(10)).await;
                ask(visitor, &open_of(number, 1)).await;
                ask(visitor, &close_of(number, 2)).await;
            }
        };
        timeout(PATIENCE, left)
            .await
            .expect("the document leaves memory");
    }
}

fn open(request_id: u64) -> ClientMessage {
    open_of(7, request_id)
}

fn open_of(number: u128, request_id: u64) -> ClientMessage {
    ClientMessage::Open {
        request_id,
        document: document(number),
        state_vector: EncodedBytes::encode(&empty_state_vector()),
    }
}

fn update(request_id: u64, update: &[u8]) -> ClientMessage {
    ClientMessage::Update {
        request_id,
        document: document(7),
        update: EncodedBytes::encode(update),
    }
}

/// The state `{}` of the Yjs client 1 at clock 1, as an editor's awareness sends it.
fn presence(request_id: u64) -> ClientMessage {
    ClientMessage::Presence {
        request_id,
        document: document(7),
        presence: EncodedBytes::encode(&[1, 1, 1, 2, b'{', b'}']),
    }
}

fn close_of(number: u128, request_id: u64) -> ClientMessage {
    ClientMessage::Close {
        request_id,
        document: document(number),
    }
}

async fn send(socket: &mut Socket, message: &ClientMessage) {
    let frame = to_string(message).expect("an envelope");
    socket.send(Message::text(frame)).await.expect("sent");
}

/// The next message the hub sends on `socket`.
async fn received(socket: &mut Socket) -> ServerMessage {
    from_value(next_text(socket).await).expect("a message of the hub")
}

/// Sends `message` and answers the status of the hub's answer to it.
async fn ask(socket: &mut Socket, message: &ClientMessage) -> ReplyStatus {
    send(socket, message).await;
    loop {
        if let ServerMessage::Answer { status, .. } = received(socket).await {
            return status;
        }
    }
}

/// The update of somebody who typed `words` into an empty document.
fn typed(words: &str) -> Vec<u8> {
    Client::new(None, 1).typed(words)
}

#[tokio::test]
async fn two_messages_of_one_socket_reach_the_hub_as_one_connection() {
    let served = served(config()).await;
    let mut ada = served.socket("ada").await;

    let opened = ask(&mut ada, &open(1)).await;
    // The hub takes an update only from the connection that opened the document.
    let updated = ask(&mut ada, &update(2, &typed("hello"))).await;

    assert_eq!(
        (opened, updated),
        (ReplyStatus::Acknowledged, ReplyStatus::Acknowledged)
    );
}

#[tokio::test]
async fn an_update_of_one_socket_reaches_another_that_has_the_document_open() {
    let served = served(config()).await;
    let (mut ada, mut grace) = (served.socket("ada").await, served.socket("grace").await);
    ask(&mut ada, &open(1)).await;
    ask(&mut grace, &open(1)).await;

    ask(&mut ada, &update(2, &typed("hello"))).await;

    let ServerMessage::Push(ServerPush::Update { update, .. }) = received(&mut grace).await else {
        panic!("grace is sent the update");
    };
    assert_eq!(text_of(&update.decode(1 << 20).expect("base64")), "hello");
}

#[tokio::test]
async fn a_socket_that_has_not_signed_in_is_answered_closed() {
    let served = served(config()).await;
    let mut anonymous = connect(&served.listener).await;

    let opened = ask(&mut anonymous, &open(1)).await;

    assert_eq!(opened, ReplyStatus::Closed);
    assert_eq!(served.store.loads(), 0);
}

#[tokio::test]
async fn an_update_whose_handler_is_dropped_after_the_append_still_reaches_the_others() {
    let served = served(config()).await;
    let (mut ada, mut grace) = (served.socket("ada").await, served.socket("grace").await);
    ask(&mut ada, &open(1)).await;
    ask(&mut grace, &open(1)).await;

    // The store keeps ada's update and does not return; her socket is ended meanwhile, which
    // drops the handler that waits for the hub.
    let held = served.store.hold().await;
    send(&mut ada, &update(2, &typed("hello"))).await;
    let kept = async {
        while served.store.kept(document(7)).await == 0 {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(PATIENCE, kept).await.expect("the update is kept");
    let of_ada = served.signed_in.lock().expect("the contexts")["ada"].clone();
    of_ada.close();
    let stats = Arc::clone(&served.stats);
    until(
        || stats.closes(CloseReason::SlowPeer) > 0,
        "ada's socket ended",
    )
    .await;
    drop(held);

    let ServerMessage::Push(ServerPush::Update { update, .. }) = received(&mut grace).await else {
        panic!("grace is sent the update");
    };
    assert_eq!(text_of(&update.decode(1 << 20).expect("base64")), "hello");
}

#[tokio::test]
async fn a_socket_that_ends_is_lost_to_the_hub_and_its_documents_leave_memory() {
    let served = served(config()).await;
    let (mut ada, mut grace) = (served.socket("ada").await, served.socket("grace").await);
    ask(&mut ada, &open(1)).await;

    ada.close(None).await.expect("closed");

    served.document_left_memory(&mut grace, 7).await;
}

#[tokio::test]
async fn a_socket_that_ends_leaves_the_others_presence() {
    let served = served(config()).await;
    let (mut ada, mut grace) = (served.socket("ada").await, served.socket("grace").await);
    ask(&mut ada, &open(1)).await;
    ask(&mut grace, &open(1)).await;
    ask(&mut ada, &presence(2)).await;
    let ServerMessage::Push(ServerPush::Presence { .. }) = received(&mut grace).await else {
        panic!("grace is shown ada");
    };

    ada.close(None).await.expect("closed");

    let ServerMessage::Push(ServerPush::Presence { presence, .. }) = received(&mut grace).await
    else {
        panic!("grace is told ada left");
    };
    // The Yjs client 1 at clock 1 with the state `null`.
    assert_eq!(
        presence.decode(64).expect("base64"),
        [1, 1, 1, 4, b'n', b'u', b'l', b'l']
    );
}

#[tokio::test]
async fn a_socket_the_hub_closed_after_a_full_queue_is_lost_to_the_hub_and_its_documents_leave_memory()
 {
    let served = served(config().send_buffer(1)).await;
    let (mut slow, mut grace) = (served.socket("lin").await, served.socket("grace").await);
    ask(&mut slow, &open(1)).await;
    ask(&mut slow, &open_of(8, 2)).await;
    ask(&mut grace, &open(1)).await;

    // `slow` reads nothing from here on. The same large update again and again changes the
    // document once and is sent to `slow` every time, until what it has not read fills its
    // socket and then its queue.
    let large = update(2, &typed(&"x".repeat(512 * 1024)));
    let stats = Arc::clone(&served.stats);
    let filled = async {
        while stats.closes(CloseReason::SlowPeer) == 0 {
            ask(&mut grace, &large).await;
        }
    };
    timeout(PATIENCE, filled)
        .await
        .expect("the hub closes the slow socket");

    // Nothing was sent about document 8: only the end of the socket takes it from memory.
    served.document_left_memory(&mut grace, 8).await;
}
