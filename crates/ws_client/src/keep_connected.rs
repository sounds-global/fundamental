//! [`keep_connected`] — sessions on one connection, reconnecting on the crate's schedule.

use std::future::Future;
use std::time::Duration;

use fundamental_core::retry::Entropy;
use tracing::{debug, info, instrument};
use web_time::Instant;

use crate::connect_failure::ConnectFailure;
use crate::reconnect_hint::ReconnectHint;
use crate::reconnect_schedule::ReconnectSchedule;
use crate::sync_client::{SessionEnd, next_wait, sleep};
use crate::{SessionOutcome, WaitCause, WsLink};

/// Connects to `url` and runs `session` on the link, again after each lost connection.
///
/// A failed connect and a session that answers [`SessionOutcome::Lost`] are each followed by
/// the wait [`SyncClient`](crate::SyncClient) would make, on the same schedule, and then by a
/// new connection. It returns when a session answers [`SessionOutcome::Done`]; dropping the
/// future ends it too.
#[instrument(skip(session))]
pub async fn keep_connected(url: &str, session: impl AsyncFnMut(&WsLink) -> SessionOutcome) {
    let mut schedule = ReconnectSchedule::new();
    keep(
        &mut schedule,
        sleep,
        || WsLink::connect_hinted(url),
        WsLink::close_hint,
        session,
    )
    .await;
}

/// The loop of [`keep_connected`], over a link, a schedule and a clock a test can script.
async fn keep<E, L, P, PF, C, CF>(
    schedule: &mut ReconnectSchedule<E>,
    mut pause: P,
    mut connect: C,
    close_hint: impl Fn(&L) -> Option<ReconnectHint>,
    mut session: impl AsyncFnMut(&L) -> SessionOutcome,
) where
    E: Entropy,
    P: FnMut(Duration) -> PF,
    PF: Future<Output = ()>,
    C: FnMut() -> CF,
    CF: Future<Output = Result<L, ConnectFailure>>,
{
    loop {
        let end = match connect().await {
            Ok(link) => {
                let connected = Instant::now();
                if session(&link).await == SessionOutcome::Done {
                    info!("the session is done; the connection is not kept");
                    return;
                }
                let hint = close_hint(&link);
                SessionEnd::LostAfterConnected {
                    lived: connected.elapsed(),
                    hint,
                    cause: WaitCause::or_hinted(WaitCause::Closed, hint),
                }
            }
            Err(failure) => failed_to_connect(&failure),
        };
        // `next_wait` logs the cause; only a `SyncClient` publishes it.
        let (delay, _cause) = next_wait(schedule, end);
        pause(delay).await;
    }
}

fn failed_to_connect(failure: &ConnectFailure) -> SessionEnd {
    debug!(error = %failure.error, hint = ?failure.hint, "connect failed");
    SessionEnd::FailedToConnect {
        hint: failure.hint,
        cause: WaitCause::of(&failure.error, failure.hint),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::future::ready;

    use fundamental_core::retry::SeededEntropy;
    use futures::executor::block_on;

    use super::*;
    use crate::TransportError;

    /// What one connection attempt of a scripted run does.
    enum Step {
        ConnectFails,
        Session(SessionOutcome),
    }

    /// The link a step connects: its session's outcome stands in for the socket.
    fn connect(step: Option<Step>) -> Result<SessionOutcome, ConnectFailure> {
        match step {
            Some(Step::Session(outcome)) => Ok(outcome),
            Some(Step::ConnectFails) => Err(TransportError::Connect("scripted".to_string()).into()),
            None => panic!("the loop went on past its script"),
        }
    }

    /// Runs the loop over `plan` with seed 7, answering the waits it made and the steps left.
    fn run(plan: Vec<Step>) -> (Vec<Duration>, usize) {
        let plan = RefCell::new(VecDeque::from(plan));
        let waits = RefCell::new(Vec::new());
        let mut schedule = ReconnectSchedule::with_entropy(SeededEntropy::new(7));
        block_on(keep(
            &mut schedule,
            |delay| {
                waits.borrow_mut().push(delay);
                async {}
            },
            || ready(connect(plan.borrow_mut().pop_front())),
            |_link| None,
            async |outcome: &SessionOutcome| *outcome,
        ));
        (waits.into_inner(), plan.into_inner().len())
    }

    #[test]
    fn the_waits_between_sessions_are_the_draws_of_the_reconnect_schedule() {
        let (waits, _left) = run(vec![
            Step::ConnectFails,
            Step::ConnectFails,
            Step::Session(SessionOutcome::Lost),
            Step::Session(SessionOutcome::Lost),
            Step::ConnectFails,
            Step::Session(SessionOutcome::Done),
        ]);

        let mut schedule = ReconnectSchedule::with_entropy(SeededEntropy::new(7));
        let expected = vec![
            schedule.after_failed_connect(None),
            schedule.after_failed_connect(None),
            schedule.after_lost_session(Duration::ZERO, None).0,
            schedule.after_lost_session(Duration::ZERO, None).0,
            schedule.after_failed_connect(None),
        ];
        assert_eq!(waits, expected);
    }

    #[test]
    fn a_session_that_is_done_ends_the_loop() {
        let (waits, left) = run(vec![
            Step::Session(SessionOutcome::Done),
            Step::Session(SessionOutcome::Lost),
        ]);

        assert_eq!(waits, Vec::<Duration>::new(), "no wait follows Done");
        assert_eq!(left, 1, "no connection follows Done");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tracing_test::traced_test]
    #[test]
    fn a_lost_connection_is_logged_with_its_fields_and_not_as_a_sync_connection() {
        run(vec![
            Step::Session(SessionOutcome::Lost),
            Step::Session(SessionOutcome::Done),
        ]);

        logs_assert(|lines: &[&str]| {
            // What follows the target, which names the module `sync_client`.
            let lost: Vec<&str> = lines
                .iter()
                .filter_map(|line| line.rsplit(": ").next())
                .filter(|event| event.contains("connection lost"))
                .collect();
            let fields = ["lived_ms=", "reset=", "cause=Closed", "delay_ms="];
            match lost.as_slice() {
                [event]
                    if !event.contains("sync")
                        && fields.iter().all(|field| event.contains(field)) =>
                {
                    Ok(())
                }
                _ => Err(format!("the lost connection was logged as {lost:?}")),
            }
        });
    }
}
