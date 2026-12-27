//! A gate that fails refuses the update it was asked about, and the failure is logged once, as
//! an error, with what the gate said.

mod support;

use fundamental_yrs::wire::{ReplyStatus, ServerMessage};
use support::{Client, document, hub};
use tracing_test::traced_test;

const FAILED: &str = "the hub could not do what was asked";
/// The gate's failure, as the cause of the hub's.
const SOURCE: &str = "error.sources=[The document could not be saved]";

#[traced_test]
#[tokio::test]
async fn an_error_in_the_gate_is_a_refusal_logged_once() {
    let (hub, _store) = hub();
    let mut unchecked = Client::new(Some("unchecked"), 1);
    unchecked.open(&hub, document(7)).await;

    let answer = unchecked.write(&hub, document(7), "secret words").await;

    let told = ServerMessage::answer(unchecked.last_request(), ReplyStatus::Refused);
    assert_eq!(answer, told);
    logs_assert(|lines| {
        let of_the_gate: Vec<_> = lines
            .iter()
            .filter(|line| line.contains(FAILED) || line.contains(SOURCE))
            .collect();
        match of_the_gate.as_slice() {
            [line] if line.contains(FAILED) && line.contains("ERROR") && line.contains(SOURCE) => {
                Ok(())
            }
            other => Err(format!("wanted one error line with its source: {other:#?}")),
        }
    });
}
