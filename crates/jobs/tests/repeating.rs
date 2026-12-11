//! A repeating job that answers done is due again: its effect and its next occurrence commit
//! together, it never gets a fired mark, and the occurrences missed while nothing drained are not
//! replayed. "Not before" and "defer" keep their meaning, and a one-shot job is unaffected.

mod support;

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use fundamental_core::Variant as _;
use fundamental_jobs::{JobHandler, JobInterval, JobsDrain, Scheduled, ScheduledJob};
use fundamental_runtime::OutboxDrain;
use fundamental_sql::SqlPool;
use support::{
    Effect, Recording, Scripted, Step, Ticking, database_now, effects, job, quick, schedule_at,
    subject,
};
use tracing_test::traced_test;

const TICK: Ticking = Ticking::Tick;

fn drain<H: JobHandler<Ticking>>(pool: &SqlPool, handler: Arc<H>) -> JobsDrain<Ticking, H> {
    JobsDrain::new(
        pool.clone(),
        handler,
        fundamental_jobs::JobsSettings {
            defer_secs: 2,
            ..quick()
        },
    )
    .expect("a drain")
}

/// The next grid instant of the two-second job after `instant`.
fn next_grid(instant: DateTime<Utc>) -> DateTime<Utc> {
    JobInterval::new(Duration::from_secs(2))
        .expect("an interval")
        .next_occurrence(instant)
        .expect("in range")
}

/// Puts the repeating row in the table, due at `due`.
async fn arm(pool: &SqlPool, due: DateTime<Utc>) {
    let scheduled = schedule_at(pool, TICK, &subject(TICK.value()), due)
        .await
        .expect("scheduled");
    assert_eq!(scheduled, Scheduled::Created);
}

async fn tick(pool: &SqlPool) -> ScheduledJob {
    job(pool, TICK, &subject(TICK.value()))
        .await
        .expect("the repeating job's row")
}

/// Ticks `drain` until the handler has been asked `attempts` times, for at most ten seconds.
async fn until_asked(pool: &SqlPool, drain: &dyn OutboxDrain, attempts: usize) -> Vec<Effect> {
    for _ in 0..100 {
        drain.drain(100).await.expect("a drain tick");
        let effects = effects(pool).await;
        if effects.len() >= attempts {
            return effects;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the handler was not asked {attempts} times");
}

#[tokio::test]
async fn a_repeating_job_that_answers_done_is_due_at_the_next_grid_instant() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let due = database_now(&pool).await - TimeDelta::seconds(1);
    arm(&pool, due).await;
    let drain = drain(&pool, Recording::new());

    let report = drain.drain(100).await.expect("a drain tick");

    assert_eq!(report.claimed, 1);
    let fired = effects(&pool).await;
    assert_eq!(fired.len(), 1, "the effect committed");
    assert_eq!(
        fired[0].due_at, due,
        "the job sees the occurrence it was armed for"
    );
    let row = tick(&pool).await;
    assert_eq!(
        row.fired_at(),
        None,
        "a repeating job carries no fired mark"
    );
    assert_eq!(row.due_at(), next_grid(fired[0].fired_at));
    assert_eq!(row.next_attempt_at(), row.due_at());
    assert!(row.due_at() > fired[0].fired_at);
    assert_eq!(row.attempts(), 0);
    assert_eq!(row.last_error(), None);
}

#[tokio::test]
async fn a_row_many_intervals_overdue_fires_once_then_waits_for_the_grid() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let due = database_now(&pool).await - TimeDelta::minutes(10);
    arm(&pool, due).await;
    let drain = drain(&pool, Recording::new());

    drain.drain(100).await.expect("a drain tick");

    let fired = effects(&pool).await;
    assert_eq!(fired.len(), 1, "no occurrence in between is fired");
    assert_eq!(
        fired[0].due_at, due,
        "after downtime the occurrence lies in the past"
    );
    let row = tick(&pool).await;
    assert_eq!(row.due_at(), next_grid(fired[0].fired_at));
}

#[tokio::test]
async fn a_repeating_job_that_postpones_fires_at_that_instant_then_returns_to_the_grid() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let due = database_now(&pool).await - TimeDelta::seconds(1);
    arm(&pool, due).await;
    let drain = drain(
        &pool,
        Scripted::new([Step::PostponeBy(TimeDelta::seconds(3)), Step::Done]),
    );

    drain.drain(100).await.expect("a drain tick");
    let postponing = effects(&pool).await;
    let new_due = postponing[0].fired_at + TimeDelta::seconds(3);
    let postponed = tick(&pool).await;
    assert_eq!(postponed.due_at(), new_due);
    assert_eq!(postponed.fired_at(), None);

    let effects = until_asked(&pool, &drain, 2).await;
    assert!(effects[1].fired_at >= new_due, "never before its new due");
    assert_eq!(effects[1].due_at, new_due);
    let row = tick(&pool).await;
    assert_eq!(row.fired_at(), None);
    assert_eq!(row.due_at(), next_grid(effects[1].fired_at));
}

#[tokio::test]
async fn a_repeating_job_that_defers_keeps_its_due_and_counts_no_failure() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let due = database_now(&pool).await - TimeDelta::seconds(1);
    arm(&pool, due).await;
    let drain = drain(&pool, Scripted::new([Step::Defer]));

    drain.drain(100).await.expect("a drain tick");

    let row = tick(&pool).await;
    assert_eq!(row.fired_at(), None);
    assert_eq!(row.due_at(), due, "a deferral keeps the due time");
    assert_eq!(row.attempts(), 0);
    assert_eq!(row.last_error(), None);
}

#[tokio::test]
async fn a_repeating_job_whose_effect_fails_stays_due_for_the_same_occurrence() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let due = database_now(&pool).await - TimeDelta::seconds(1);
    arm(&pool, due).await;
    let drain = drain(&pool, Recording::refusing(1));

    drain.drain(100).await.expect("a drain tick");

    assert!(effects(&pool).await.is_empty());
    let row = tick(&pool).await;
    assert_eq!(row.due_at(), due, "no next occurrence was written");
    assert_eq!(row.fired_at(), None);
    assert_eq!(row.attempts(), 1);
}

#[tokio::test]
#[traced_test]
async fn the_drain_counts_a_repeated_run_apart_from_a_one_shot_fire() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let due = database_now(&pool).await - TimeDelta::seconds(1);
    arm(&pool, due).await;
    let hold = subject("hold/1");
    let scheduled = schedule_at(&pool, Ticking::HoldLapse, &hold, due)
        .await
        .expect("scheduled");
    assert_eq!(scheduled, Scheduled::Created);
    let drain = drain(&pool, Recording::new());

    let report = drain.drain(100).await.expect("a drain tick");

    assert_eq!(report.claimed, 2);
    assert!(logs_contain(
        "job drain tick answered claimed=2 fired=1 postponed=0 deferred=0 repeated=1"
    ));
    let one_shot = job(&pool, Ticking::HoldLapse, &hold)
        .await
        .expect("the job");
    assert!(
        one_shot.fired_at().is_some(),
        "a one-shot job keeps its fired mark"
    );
    assert_eq!(effects(&pool).await.len(), 2);
}
