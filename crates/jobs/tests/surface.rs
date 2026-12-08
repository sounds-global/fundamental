//! A `JobsSurface` refuses a bad declaration before it starts, and once started fires what falls
//! due and stops cleanly. At start it says which pending jobs are stored under a kind it does not
//! serve, and starts anyway: another app may be the one serving that kind.

mod support;

use std::time::Duration;

use chrono::TimeDelta;
use fundamental_core::Error as _;
use fundamental_db::IsolationLevel;
use fundamental_jobs::{JobKind, JobSubject, JobsSettings, JobsSurface, ScheduleJobs, Scheduled};
use fundamental_macros::Variant;
use fundamental_runtime::Surface;
use fundamental_sql::SqlPool;
use support::{Deadline, Effect, OldDeadline, Recording, database_now, effects, subject};
use tracing_test::traced_test;

/// What the surface logs when it finds pending jobs of a kind it does not serve.
const UNSERVED: &str = "pending jobs are stored under kinds this surface does not serve";

fn polling_often() -> JobsSettings {
    JobsSettings {
        poll_interval_ms: 100,
        ..support::quick()
    }
}

async fn schedule<K: JobKind>(pool: &SqlPool, kind: K, subject: &JobSubject, due_in: TimeDelta) {
    let due = database_now(pool).await + due_in;
    let outcome = pool
        .transaction(IsolationLevel::Serializable, async |tx| {
            tx.schedule(kind, subject, due).await
        })
        .await
        .expect("scheduled");
    assert_eq!(outcome, Scheduled::Created);
}

/// Waits until a fire has committed its effect, for at most five seconds.
async fn fired(pool: &SqlPool) -> Vec<Effect> {
    for _ in 0..50 {
        let fired = effects(pool).await;
        if !fired.is_empty() {
            return fired;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Vec::new()
}

/// Exactly `expected` logged lines are the start-up error.
fn unserved_errors(expected: usize) -> impl Fn(&[&str]) -> Result<(), String> {
    move |lines| {
        let found = lines
            .iter()
            .filter(|line| line.contains("ERROR") && line.contains(UNSERVED))
            .count();
        if found == expected {
            Ok(())
        } else {
            Err(format!("{found} start-up errors, not {expected}"))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
enum Twice {
    #[variant(value = "same")]
    First,
    #[variant(value = "same")]
    Second,
}

impl JobKind for Twice {}

#[tokio::test]
async fn a_surface_refuses_duplicate_kinds_and_bad_settings() {
    let (_schema, pool) = support::schema_with_jobs().await;

    let kinds = JobsSurface::<Twice, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        JobsSettings::default(),
    )
    .err()
    .expect("refused");
    let settings = JobsSurface::<Deadline, Recording>::new(
        "jobs",
        pool,
        Recording::new(),
        JobsSettings {
            lease_secs: 0,
            ..JobsSettings::default()
        },
    )
    .err()
    .expect("refused");

    assert_eq!(kinds.error_code(), "JOBS_002");
    assert_eq!(settings.error_code(), "JOBS_010");
}

#[tokio::test]
async fn a_started_surface_fires_what_falls_due_and_stops() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let surface = JobsSurface::<Deadline, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        JobsSettings {
            poll_interval_ms: 100,
            ..support::quick()
        },
    )
    .expect("a surface");
    let guard = Box::new(surface).start().await.expect("started");

    let hold = subject("hold/1");
    let due = database_now(&pool).await + TimeDelta::milliseconds(300);
    let outcome = pool
        .transaction(IsolationLevel::Serializable, async |tx| {
            tx.schedule(Deadline::HoldLapse, &hold, due).await
        })
        .await
        .expect("scheduled");
    assert_eq!(outcome, Scheduled::Created);

    let mut fired = Vec::new();
    for _ in 0..50 {
        fired = effects(&pool).await;
        if !fired.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    guard.stop().await.expect("a clean stop");

    assert_eq!(fired.len(), 1);
    assert!(fired[0].fired_at >= fired[0].due_at);
}

#[tokio::test]
#[traced_test]
async fn a_surface_starting_beside_pending_jobs_of_kinds_it_does_not_serve_logs_one_error() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let far = TimeDelta::hours(1);
    schedule(&pool, Deadline::BouwcheckDue, &subject("site/1"), far).await;
    schedule(&pool, Deadline::BouwcheckDue, &subject("site/2"), far).await;
    schedule(&pool, Deadline::AutoClose, &subject("pin/1"), far).await;
    schedule(&pool, Deadline::HoldLapse, &subject("hold/1"), far).await;
    let surface = JobsSurface::<OldDeadline, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        polling_often(),
    )
    .expect("a surface serving only hold.lapse");

    let guard = Box::new(surface)
        .start()
        .await
        .expect("started all the same");

    logs_assert(unserved_errors(1));
    assert!(logs_contain(
        "kinds=[\"bouwcheck.due\", \"pin.auto-close\"]"
    ));
    assert!(logs_contain(
        "counts={\"bouwcheck.due\": 2, \"pin.auto-close\": 1}"
    ));
    assert!(logs_contain("jobs.unserved_kinds{surface=\"jobs\"}"));

    schedule(
        &pool,
        OldDeadline::HoldLapse,
        &subject("hold/2"),
        TimeDelta::milliseconds(300),
    )
    .await;
    let fired = fired(&pool).await;
    guard.stop().await.expect("a clean stop");

    assert_eq!(fired.len(), 1, "it fires the jobs it does serve");
    assert_eq!(fired[0].kind, "hold.lapse");
    assert_eq!(fired[0].subject, "hold/2");
}

#[tokio::test]
#[traced_test]
async fn a_surface_serving_every_pending_kind_logs_no_error() {
    let (_schema, pool) = support::schema_with_jobs().await;
    schedule(
        &pool,
        Deadline::BouwcheckDue,
        &subject("site/1"),
        TimeDelta::hours(1),
    )
    .await;
    schedule(
        &pool,
        Deadline::HoldLapse,
        &subject("hold/1"),
        TimeDelta::milliseconds(300),
    )
    .await;
    let surface = JobsSurface::<Deadline, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        polling_often(),
    )
    .expect("a surface serving every deadline");

    let guard = Box::new(surface).start().await.expect("started");
    let fired = fired(&pool).await;
    guard.stop().await.expect("a clean stop");

    logs_assert(unserved_errors(0));
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].kind, "hold.lapse");
}

#[tokio::test]
#[traced_test]
async fn a_fired_job_of_a_kind_the_surface_does_not_serve_is_not_reported() {
    let (_schema, pool) = support::schema_with_jobs().await;
    schedule(
        &pool,
        Deadline::BouwcheckDue,
        &subject("site/1"),
        -TimeDelta::seconds(1),
    )
    .await;
    let every_deadline = JobsSurface::<Deadline, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        polling_often(),
    )
    .expect("a surface serving every deadline");
    let guard = Box::new(every_deadline).start().await.expect("started");
    assert_eq!(fired(&pool).await.len(), 1, "the job fired");
    guard.stop().await.expect("a clean stop");

    let only_hold_lapse = JobsSurface::<OldDeadline, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        polling_often(),
    )
    .expect("a surface serving only hold.lapse");
    let guard = Box::new(only_hold_lapse).start().await.expect("started");
    guard.stop().await.expect("a clean stop");

    logs_assert(unserved_errors(0));
}
