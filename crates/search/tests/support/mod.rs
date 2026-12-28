//! An engine that gives recorded answers, and a clock that does not wait.

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Json, Response};
use chrono::{DateTime, Utc};
use fundamental_search::MeilisearchClock;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::mem;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;

/// A request the adapter sent.
pub struct Sent {
    /// The method, and the path with its query.
    pub line: String,
    /// The bearer key.
    pub key: String,
    /// The JSON body, or null.
    pub body: Value,
    /// The path, every header and the body.
    pub raw: String,
}

#[derive(Default)]
struct Exchange {
    answers: VecDeque<(u16, Value)>,
    requests: Vec<Sent>,
}

/// An HTTP server that gives each request the next of its answers and keeps the requests.
pub struct Recorded {
    address: String,
    exchange: Arc<Mutex<Exchange>>,
}

impl Recorded {
    pub async fn start(answers: Vec<(u16, Value)>) -> Self {
        let exchange = Arc::new(Mutex::new(Exchange::default()));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let address = format!("http://{}", listener.local_addr().expect("an address"));
        let app = Router::new()
            .fallback(record)
            .with_state(Arc::clone(&exchange));
        tokio::spawn(async move { axum::serve(listener, app).await });
        let engine = Self { address, exchange };
        engine.answer(answers);
        engine
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    /// Adds answers for the next requests.
    pub fn answer(&self, answers: Vec<(u16, Value)>) {
        self.exchange
            .lock()
            .expect("a lock")
            .answers
            .extend(answers);
    }

    /// The requests since the last call.
    pub fn requests(&self) -> Vec<Sent> {
        mem::take(&mut self.exchange.lock().expect("a lock").requests)
    }
}

async fn record(
    State(exchange): State<Arc<Mutex<Exchange>>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let key = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_owned();
    let mut exchange = exchange.lock().expect("a lock");
    exchange.requests.push(Sent {
        line: format!("{method} {uri}"),
        key,
        body: serde_json::from_slice(&body).unwrap_or_default(),
        raw: format!("{uri} {headers:?} {}", String::from_utf8_lossy(&body)),
    });
    let (status, answer) = exchange
        .answers
        .pop_front()
        .unwrap_or_else(|| (500, json!({ "code": "no_answer_recorded" })));
    let status = StatusCode::from_u16(status).expect("a status");
    (status, Json(answer)).into_response()
}

/// A clock that stands still and whose pauses are over at once.
pub struct StillClock;

impl StillClock {
    pub const NOW: DateTime<Utc> = DateTime::from_timestamp(1_800_000_000, 0).expect("a moment");
}

impl MeilisearchClock for StillClock {
    fn now(&self) -> DateTime<Utc> {
        Self::NOW
    }

    async fn sleep(&self, _pause: Duration) {}
}
