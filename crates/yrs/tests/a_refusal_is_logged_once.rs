//! Why a hub refused a message is logged once: at debug when the message was at fault, at error
//! when the gate, the store or the stored document failed, and never with an update's content.

mod support;

use fundamental_yrs::DocumentStore;
use fundamental_yrs::wire::EncodedBytes;
use serde_json::to_string;
use support::{Client, document, hub};
use tracing_test::traced_test;

const REFUSED: &str = "the message is refused";
const FAILED: &str = "the hub could not do what was asked";

/// Whether the log holds `event` exactly once, at `level`, and the other event not at all.
fn logged_once(lines: &[&str], event: &str, level: &str) -> Result<(), String> {
    let of_a_refusal: Vec<_> = lines
        .iter()
        .filter(|line| line.contains(REFUSED) || line.contains(FAILED))
        .collect();
    match of_a_refusal.as_slice() {
        [line] if line.contains(event) && line.contains(level) => Ok(()),
        other => Err(format!("wanted one {level} line of `{event}`: {other:#?}")),
    }
}

#[traced_test]
#[tokio::test]
async fn an_update_the_gate_says_no_to_is_logged_once_at_debug() {
    let (hub, _store) = hub();
    let mut muted = Client::new(Some("muted"), 1);
    muted.open(&hub, document(7)).await;

    muted.write(&hub, document(7), "secret words").await;

    logs_assert(|lines| logged_once(lines, REFUSED, "DEBUG"));
}

#[traced_test]
#[tokio::test]
async fn a_refusal_is_logged_without_the_update() {
    let (hub, _store) = hub();
    let mut muted = Client::new(Some("muted"), 1);
    muted.open(&hub, document(7)).await;
    let update = muted.typed("secret words");
    let on_the_wire = to_string(&EncodedBytes::encode(&update)).expect("a string");

    muted.update(&hub, document(7), &update).await;

    assert!(logs_contain(REFUSED));
    assert!(!logs_contain("secret words"));
    assert!(!logs_contain(on_the_wire.trim_matches('"')));
}

#[traced_test]
#[tokio::test]
async fn an_update_the_gate_fails_on_is_logged_once_at_error() {
    let (hub, _store) = hub();
    let mut unchecked = Client::new(Some("unchecked"), 1);
    unchecked.open(&hub, document(7)).await;

    unchecked.write(&hub, document(7), "secret words").await;

    logs_assert(|lines| logged_once(lines, FAILED, "ERROR"));
}

#[traced_test]
#[tokio::test]
async fn an_update_the_store_fails_to_append_is_logged_once_at_error() {
    let (hub, store) = hub();
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;
    store.set_unavailable(true);

    ada.write(&hub, document(7), "secret words").await;

    logs_assert(|lines| logged_once(lines, FAILED, "ERROR"));
}

#[traced_test]
#[tokio::test]
async fn a_stored_log_that_is_no_update_is_logged_once_at_error() {
    let (hub, store) = hub();
    store.append(document(7), &[255]).await.expect("an append");
    let mut ada = Client::new(Some("ada"), 1);

    ada.open(&hub, document(7)).await;

    logs_assert(|lines| logged_once(lines, FAILED, "ERROR"));
}
