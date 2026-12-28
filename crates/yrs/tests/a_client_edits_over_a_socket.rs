//! A `DocumentClient` and a hub over a real loopback socket: what the client changes reaches
//! the hub's store, also what it changed while the socket was gone, once
//! `fundamental_ws_client` has connected again.

#![cfg(feature = "client")]

mod support;

use fundamental_core::{AuthenticatedPrincipal, UserId};
use fundamental_ws::test_support::serve as serve_ws;
use fundamental_ws::{Route, WsConfig, WsContext, WsResult, WsRouter};
use fundamental_ws_client::{SessionOutcome, WsLink, keep_connected};
use fundamental_ws_wire::WsEnvelope;
use fundamental_yrs::client::{DocumentClient, DocumentEvents, SaveState, serve};
use fundamental_yrs::hub::{DocumentHub, DocumentHubBuilder, HandSetClock, WsConnection};
use futures::StreamExt as _;
use serde::Deserialize;
use serde_json::json;
use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{Client, CountingStore, Everyone, document, text_of};
use tokio::time::timeout;

/// How long the test waits for the client and the hub; the wait before a reconnect is in it.
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct Login {
    request_id: u64,
}

/// The context of the socket that signed in last: the test ends the socket through it.
type SignedIn = Arc<Mutex<Option<WsContext>>>;

/// Binds a principal to the socket, a stand-in for a verified login, and answers the request.
async fn login(signed_in: SignedIn, context: WsContext, login: Login) -> WsResult<()> {
    let principal = AuthenticatedPrincipal {
        user_id: UserId::new("ada".to_owned()),
        device_id: None,
        scopes: Vec::new(),
        expires_at: 0,
    };
    context.bind_principal("ada", principal)?;
    *signed_in.lock().expect("the context") = Some(context.clone());
    context
        .send(json!({ "request_id": login.request_id, "authenticated": true }))
        .await
}

/// Signs in on `link`, as an app does before it serves a document on it.
async fn sign_in(link: &WsLink) -> bool {
    let request_id = link.next_request_id();
    let envelope = WsEnvelope::new("login", json!({ "request_id": request_id }));
    link.request(request_id, envelope).await.is_ok()
}

/// Waits until the client reads `state`.
async fn reads(client: &RefCell<DocumentClient>, events: &mut DocumentEvents, state: SaveState) {
    while client.borrow().state() != state {
        events.next().await.expect("the client is there");
    }
}

#[tokio::test]
async fn what_a_client_changes_before_and_while_its_socket_is_gone_is_in_the_hubs_store() {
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
    let config = WsConfig::new("127.0.0.1:0".parse().expect("an address"));
    let (listener, _stats) = serve_ws(config, router).await;
    let url = format!("ws://{}", listener.local_addr());
    let (client, mut events) = DocumentClient::new(document(7));
    let client = RefCell::new(client);
    let editor = Client::new(None, 1);

    let connection = keep_connected(&url, async |link: &WsLink| {
        if !sign_in(link).await {
            return SessionOutcome::Lost;
        }
        serve(&client, link).await
    });
    let edits = async {
        reads(&client, &mut events, SaveState::AllAcknowledged).await;
        let online = editor.typed("online ");
        client.borrow_mut().change(&online).expect("an update");
        reads(&client, &mut events, SaveState::AllAcknowledged).await;

        let socket = signed_in.lock().expect("the context").take();
        socket.expect("the client signed in").close();
        reads(&client, &mut events, SaveState::Offline).await;
        let offline = editor.typed("offline");
        client.borrow_mut().change(&offline).expect("an update");
        reads(&client, &mut events, SaveState::AllAcknowledged).await;
    };
    tokio::select! {
        () = connection => panic!("the document stays open for the client"),
        done = timeout(PATIENCE, edits) => done.expect("the hub acknowledges every change"),
    }

    let kept = store.stored(document(7)).await.open(document(7));
    let kept = kept.expect("the stored document opens").snapshot();
    assert_eq!(text_of(&kept), "online offline");
}
