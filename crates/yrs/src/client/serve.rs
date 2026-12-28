//! [`serve`]: a [`DocumentClient`] on one connection of `fundamental_ws_client`.

use crate::client::DocumentClient;
use crate::wire::{ClientMessage, ServerMessage};
use fundamental_ws_client::{SessionOutcome, TransportError, WsLink, WsPush};
use fundamental_ws_wire::WsEnvelope;
use futures::stream::FuturesUnordered;
use futures::{FutureExt as _, StreamExt as _, select};
use serde_json::{Value, from_value, json, to_value};
use std::cell::RefCell;
use std::error::Error;
use std::future::poll_fn;
use tracing::{debug, instrument, warn};

/// Runs `client` on `link`: opens its document, sends what the app changes and hands the
/// client what the hub answers and pushes, until the connection is lost or the document is
/// closed for the client.
///
/// It is the session of
/// [`keep_connected`](fundamental_ws_client::keep_connected), which reconnects on the
/// schedule of `fundamental_ws_client`: it answers [`SessionOutcome::Lost`] when the
/// connection ended, so the next connection opens the document again and sends what was
/// changed meanwhile, and [`SessionOutcome::Done`] once the document is closed, so nothing
/// reconnects for it. The app signs in on the link before it calls this, and changes the
/// document through the same `RefCell` while this runs. It takes the link's pushes, so one
/// link serves one document.
///
/// ```rust,no_run
/// use fundamental_core::Identifier as _;
/// use fundamental_ws_client::{WsLink, keep_connected};
/// use fundamental_yrs::DocumentId;
/// use fundamental_yrs::client::{DocumentClient, serve};
/// use std::cell::RefCell;
/// use uuid::Uuid;
///
/// # async fn run() {
/// let (client, _events) = DocumentClient::new(DocumentId::from_inner(Uuid::nil()));
/// let client = RefCell::new(client);
/// keep_connected("wss://example.test/ws", async |link: &WsLink| serve(&client, link).await)
///     .await;
/// # }
/// ```
#[instrument(level = "debug", skip_all, fields(document = %client.borrow().document().id()))]
pub async fn serve(client: &RefCell<DocumentClient>, link: &WsLink) -> SessionOutcome {
    let Some(pushes) = link.pushes() else {
        warn!("the pushes of the connection are taken, so it cannot serve the document");
        return SessionOutcome::Lost;
    };
    let mut pushes = pushes.fuse();
    let mut asked = FuturesUnordered::new();
    client.borrow_mut().connected();
    loop {
        loop {
            let message = client.borrow_mut().outgoing(|| link.next_request_id());
            let Some(message) = message else { break };
            asked.push(ask(link, message));
        }
        if client.borrow().is_closed() && asked.is_empty() {
            debug!("the document is closed for the client");
            return SessionOutcome::Done;
        }
        let mut waited = false;
        let mut changed =
            poll_fn(|context| client.borrow_mut().poll_outgoing(context, &mut waited)).fuse();
        select! {
            push = pushes.next() => {
                let Some(push) = push else { break };
                pushed(client, push);
            }
            answer = asked.select_next_some() => {
                if !answered(client, answer) && link.is_lost() {
                    break;
                }
            }
            () = changed => {}
        }
    }
    debug!("the connection is lost");
    client.borrow_mut().disconnected();
    SessionOutcome::Lost
}

/// Sends `message` and awaits the hub's answer to it.
async fn ask(link: &WsLink, message: ClientMessage) -> Result<Value, TransportError> {
    let request_id = message.request_id();
    let sent = to_value(&message).map_err(|error| TransportError::Codec(error.to_string()))?;
    let action = sent["action"].as_str().unwrap_or_default().to_owned();
    let envelope = WsEnvelope::new(action, sent["data"].clone());
    link.request(request_id, envelope).await
}

/// Hands the client the hub's answer, and says whether there was one. A reply that is not an
/// answer of a hub closes the document, unless the connection is lost and the next one
/// asks again.
fn answered(client: &RefCell<DocumentClient>, answer: Result<Value, TransportError>) -> bool {
    match answer.map(from_value::<ServerMessage>) {
        Ok(Ok(message)) => client.borrow_mut().received(message),
        Ok(Err(_)) => {
            unread("the reply is not an answer of a hub");
            client.borrow_mut().unreadable();
        }
        Err(TransportError::Closed | TransportError::Timeout) => return false,
        Err(error) => {
            let error: &(dyn Error + 'static) = &error;
            warn!(error, "the hub answered with an error");
            client.borrow_mut().unreadable();
        }
    }
    true
}

/// Hands the client a push of the hub; a push of something else on the connection is not its.
fn pushed(client: &RefCell<DocumentClient>, push: WsPush) {
    let action = push.action;
    match from_value::<ServerMessage>(json!({ "action": action, "data": push.data })) {
        Ok(message) => client.borrow_mut().received(message),
        Err(_) if !action.starts_with("document.") => {
            debug!(action, "a push that is not about a document is passed over");
        }
        Err(_) => {
            unread("the push is not one of a hub");
            client.borrow_mut().unreadable();
        }
    }
}

/// Logs why a message was not read; a serde error may quote the message, so it is not logged.
fn unread(detail: &'static str) {
    warn!(detail, "the hub's message could not be read");
}
