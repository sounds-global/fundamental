//! A `WsLink` answers a request with its reply and hands over the pushes that are not live changes.

#![cfg(not(target_arch = "wasm32"))]

use fundamental_ws_client::{WsLink, WsPush};
use fundamental_ws_wire::WsEnvelope;
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

/// A server that upgrades one connection and answers its first request with a `doc.update`
/// push and then the reply.
async fn pushing_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("ws://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        let Ok((socket, _)) = listener.accept().await else {
            return;
        };
        let Ok(mut ws) = accept_async(socket).await else {
            return;
        };
        let Some(Ok(Message::Text(text))) = ws.next().await else {
            return;
        };
        let request: Value = serde_json::from_str(text.as_str()).unwrap_or_default();
        let id = request["data"]["request_id"].as_u64().unwrap_or_default();
        let push = json!({ "action": "doc.update", "data": { "doc": "d1", "seq": 4 } });
        let reply = json!({ "request_id": id, "joined": true });
        for frame in [push, reply] {
            if ws.send(Message::text(frame.to_string())).await.is_err() {
                return;
            }
        }
        // Keeps the socket open until the client leaves.
        while ws.next().await.is_some() {}
    });
    url
}

#[tokio::test]
async fn a_link_carries_requests_and_pushes() {
    let url = pushing_server().await;
    let link = WsLink::connect(&url).await.expect("connect");
    let mut pushes = link.pushes().expect("the pushes are there once");
    assert!(link.pushes().is_none(), "the pushes are taken only once");

    let id = link.next_request_id();
    let reply = link
        .request(id, WsEnvelope::new("doc.join", json!({ "request_id": id })))
        .await
        .expect("the server replies");

    assert_eq!(reply, json!({ "request_id": id, "joined": true }));
    assert_eq!(
        pushes.next().await,
        Some(WsPush {
            action: "doc.update".to_string(),
            data: json!({ "doc": "d1", "seq": 4 }),
        })
    );
    assert!(!link.is_lost());
}

#[tokio::test]
async fn the_pushes_end_when_the_socket_closes() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("ws://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        let Ok((socket, _)) = listener.accept().await else {
            return;
        };
        if let Ok(mut ws) = accept_async(socket).await {
            let _ = ws.close(None).await;
        }
    });
    let link = WsLink::connect(&url).await.expect("connect");
    let mut pushes = link.pushes().expect("the pushes are there once");

    assert_eq!(pushes.next().await, None);
}
