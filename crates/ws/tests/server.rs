//! End-to-end tests: a real `WsServer` on an ephemeral port, driven by a tokio-tungstenite client.

use std::sync::Arc;
use std::time::Duration;

use fundamental_ws::{Route, WsConfig, WsContext, WsResult, WsRouter, WsServer};
use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::spawn;
use tokio::sync::Notify;
use tokio::time::timeout;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

#[derive(Deserialize)]
struct Chat {
    text: String,
}

#[derive(Serialize)]
struct Echo {
    echo: String,
}

async fn chat(context: WsContext, message: Chat) -> WsResult<()> {
    context.send(Echo { echo: message.text }).await
}

#[derive(Deserialize)]
struct Nothing {}

async fn hang_up(context: WsContext, _: Nothing) -> WsResult<()> {
    context.close();
    Ok(())
}

/// Answers `watching`, then tells `ended` once the connection that sent `watch` has ended.
async fn watch(context: WsContext, ended: Arc<Notify>) -> WsResult<()> {
    context.try_send(Echo {
        echo: "watching".to_string(),
    })?;
    spawn(async move {
        context.closed().await;
        ended.notify_one();
    });
    Ok(())
}

async fn start() -> (String, fundamental_ws::WsListener) {
    let router = WsRouter::new()
        .route(Route::new("chat", chat))
        .route(Route::new("hang_up", hang_up));
    serve(router).await
}

async fn serve(router: WsRouter) -> (String, fundamental_ws::WsListener) {
    let config = WsConfig::new("127.0.0.1:0".parse().expect("addr"));
    let listener = WsServer::new(config, router).serve().await.expect("serve");
    let url = format!("ws://{}", listener.local_addr());
    (url, listener)
}

async fn next_text<S>(socket: &mut S) -> String
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match socket.next().await.expect("a frame").expect("ok frame") {
            Message::Text(text) => return text.to_string(),
            _ => continue,
        }
    }
}

#[tokio::test]
async fn round_trips_a_chat_message() {
    let (url, listener) = start().await;
    let (mut socket, _) = connect_async(url).await.expect("connect");

    socket
        .send(Message::text(
            r#"{"action":"chat","data":{"text":"hi there"}}"#,
        ))
        .await
        .expect("send");

    let reply: serde_json::Value =
        serde_json::from_str(&next_text(&mut socket).await).expect("json reply");
    assert_eq!(reply["echo"], "hi there");
    listener.stop().await.expect("the server drains");
}

#[tokio::test]
async fn unknown_action_replies_ws_003() {
    let (url, listener) = start().await;
    let (mut socket, _) = connect_async(url).await.expect("connect");

    socket
        .send(Message::text(r#"{"action":"nope","data":{}}"#))
        .await
        .expect("send");

    let reply: serde_json::Value =
        serde_json::from_str(&next_text(&mut socket).await).expect("json reply");
    assert_eq!(reply["error"]["code"], "WS_003");
    listener.stop().await.expect("the server drains");
}

#[tokio::test]
async fn malformed_payload_replies_ws_002() {
    let (url, listener) = start().await;
    let (mut socket, _) = connect_async(url).await.expect("connect");

    socket
        .send(Message::text(r#"{"action":"chat","data":{"text":42}}"#))
        .await
        .expect("send");

    let reply: serde_json::Value =
        serde_json::from_str(&next_text(&mut socket).await).expect("json reply");
    assert_eq!(reply["error"]["code"], "WS_002");
    listener.stop().await.expect("the server drains");
}

#[tokio::test]
async fn a_handler_ends_its_connection_as_a_slow_peer() {
    let (url, listener) = start().await;
    let (mut socket, _) = connect_async(url).await.expect("connect");

    socket
        .send(Message::text(r#"{"action":"hang_up","data":{}}"#))
        .await
        .expect("send");

    let close = loop {
        let frame = timeout(Duration::from_secs(5), socket.next())
            .await
            .expect("closed in time")
            .expect("a frame")
            .expect("ok frame");
        if let Message::Close(close) = frame {
            break close.expect("a close frame with a code");
        }
    };
    assert_eq!(u16::from(close.code), 1008);
    assert_eq!(close.reason.as_str(), "slow_peer");
    listener.stop().await.expect("the server drains");
}

#[tokio::test]
async fn a_handler_learns_that_its_connection_ended() {
    let ended = Arc::new(Notify::new());
    let told = Arc::clone(&ended);
    let router = WsRouter::new().route(Route::new("watch", move |context, _: Nothing| {
        watch(context, Arc::clone(&told))
    }));
    let (url, listener) = serve(router).await;
    let (mut socket, _) = connect_async(url).await.expect("connect");

    socket
        .send(Message::text(r#"{"action":"watch","data":{}}"#))
        .await
        .expect("send");
    let reply: serde_json::Value =
        serde_json::from_str(&next_text(&mut socket).await).expect("json reply");
    assert_eq!(reply["echo"], "watching");
    let still_open = timeout(Duration::from_millis(100), ended.notified()).await;
    assert!(still_open.is_err(), "told while the connection was open");

    socket.close(None).await.expect("close");
    timeout(Duration::from_secs(5), ended.notified())
        .await
        .expect("told that the connection ended");
    listener.stop().await.expect("the server drains");
}

#[tokio::test]
async fn non_envelope_frame_replies_ws_002() {
    let (url, listener) = start().await;
    let (mut socket, _) = connect_async(url).await.expect("connect");

    socket
        .send(Message::text("this is not json"))
        .await
        .expect("send");

    let reply: serde_json::Value =
        serde_json::from_str(&next_text(&mut socket).await).expect("json reply");
    assert_eq!(reply["error"]["code"], "WS_002");
    listener.stop().await.expect("the server drains");
}
