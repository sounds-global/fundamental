//! A repeating job that answers done is due again: its effect and its next occurrence commit
//! together, it never gets a fired mark, and the occurrences missed while nothing drained are not
//! replayed. "Not before" and "defer" keep their meaning, and a one-shot job is unaffected.

mod support;

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use fundamental_core::Variant as _;
use fundamental_core::model::SqlDb;
use fundamental_db::OutboxClaimer;
use fundamental_jobs::{
    FireOutcome, JobBucket, JobHandler, JobInterval, JobKind, JobRelay, JobScope, JobsDrain,
    JobsSettings, Scheduled, ScheduledJob,
};
use fundamental_macros::Variant;
use fundamental_runtime::OutboxDrain;
use fundamental_sql::SqlPool;
use support::{
    Effect, Parking, Recording, Scripted, Step, Ticking, database_now, effects, job, quick,
    schedule_at, subject,
};
use tokio::sync::Notify;
use tracing_test::traced_test;

const TICK: Ticking = Ticking::Tick;

fn drain<H: JobHandler<Ticking>>(pool: &SqlPool, handler: Arc<H>) -> JobsDrain<Ticking, H> {
    JobsDrain::new(
        pool.clone(),
        handler,
        JobsSettings {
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

/// The repeating kind's stored name as a one-shot kind: scheduling a repeating kind by hand is
/// refused, and the row it names is the same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
enum Unarmed {
    #[variant(value = "tick.two-seconds")]
    Tick,
}

impl JobKind for Unarmed {}

/// Puts the repeating row in the table, due at `due`.
async fn arm(pool: &SqlPool, due: DateTime<Utc>) {
    let scheduled = schedule_at(pool, Unarmed::Tick, &subject(TICK.value()), due)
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

/// Claims the repeating job's row as a worker would, leasing it until `lease` past `now`.
async fn claim(pool: &SqlPool, now: DateTime<Utc>, lease: TimeDelta) -> ScheduledJob {
    let scope = JobScope::of::<Ticking>().in_bucket(JobBucket::of(&subject(TICK.value())));
    let claim = OutboxClaimer::<ScheduledJob, SqlDb>::claim(pool, &scope, 10, now, now + lease)
        .await
        .expect("a claim");
    claim
        .rows
        .into_iter()
        .find(|row| row.subject() == TICK.value())
        .expect("the repeating job is claimed")
}

/// Waits past a one-second lease by the database's clock.
async fn past_the_lease() {
    tokio::time::sleep(Duration::from_millis(1_300)).await;
}

/// What a worker that lost the row to another must leave exactly as it found it.
fn state(row: &ScheduledJob) -> (DateTime<Utc>, Option<DateTime<Utc>>, i64) {
    (row.due_at(), row.fired_at(), row.attempts())
}

#[tokio::test]
async fn two_drains_commit_one_effect_for_one_occurrence_of_a_repeating_job() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let due = database_now(&pool).await - TimeDelta::seconds(1);
    arm(&pool, due).await;
    let first = drain(&pool, Recording::new());
    let second = drain(&pool, Recording::new());

    let (one, other) = tokio::join!(first.drain(100), second.drain(100));
    one.expect("a drain tick");
    other.expect("a drain tick");

    let fired = effects(&pool).await;
    assert_eq!(fired.len(), 1, "one occurrence, one effect");
    assert_eq!(fired[0].due_at, due);
    let row = tick(&pool).await;
    assert_eq!(row.fired_at(), None);
    assert_eq!(
        row.due_at(),
        next_grid(fired[0].fired_at),
        "due once, on the grid"
    );
    assert_eq!(row.attempts(), 0);
}

#[tokio::test]
async fn a_worker_killed_inside_the_fire_transaction_of_a_repeating_job_fires_nothing_then_once() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let due = database_now(&pool).await - TimeDelta::seconds(1);
    arm(&pool, due).await;
    let parking = Arc::new(Parking {
        reached: Notify::new(),
    });
    let doomed = drain(&pool, Recording::parking(Arc::clone(&parking)));

    // Killed before it commits: dropping the task drops its connection, as a dead process would.
    let worker = tokio::spawn(async move {
        let _never = doomed.drain(10).await;
    });
    parking.reached.notified().await;
    worker.abort();
    let _aborted = worker.await;

    assert!(
        effects(&pool).await.is_empty(),
        "the killed fire committed nothing"
    );
    let pending = tick(&pool).await;
    assert_eq!(pending.due_at(), due, "still the same occurrence");
    assert_eq!(pending.fired_at(), None);

    past_the_lease().await;
    drain(&pool, Recording::new())
        .drain(100)
        .await
        .expect("a drain tick");

    let fired = effects(&pool).await;
    assert_eq!(fired.len(), 1, "the occurrence fires once");
    assert_eq!(fired[0].due_at, due);
    let row = tick(&pool).await;
    assert_eq!(row.due_at(), next_grid(fired[0].fired_at));
    assert_eq!(row.fired_at(), None);
}

#[tokio::test]
async fn a_worker_whose_lease_lapsed_cannot_arm_the_next_occurrence() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let now = database_now(&pool).await;
    arm(&pool, now - TimeDelta::seconds(1)).await;
    let paused = claim(&pool, now, TimeDelta::seconds(1)).await;

    past_the_lease().await;
    let _reclaimed = claim(&pool, database_now(&pool).await, TimeDelta::seconds(30)).await;
    let left = state(&tick(&pool).await);
    let late = JobRelay::<Ticking, Recording>::new(pool.clone(), Recording::new(), &quick())
        .fire(&paused)
        .await
        .expect("answered");

    assert_eq!(late, FireOutcome::Superseded);
    assert!(effects(&pool).await.is_empty());
    assert_eq!(
        state(&tick(&pool).await),
        left,
        "as the other worker left it"
    );
}

#[tokio::test]
async fn a_worker_that_claimed_an_occurrence_before_it_was_re_armed_cannot_fire_the_next_early() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let now = database_now(&pool).await;
    arm(&pool, now - TimeDelta::seconds(1)).await;
    let slow = claim(&pool, now, TimeDelta::seconds(1)).await;

    past_the_lease().await;
    drain(&pool, Recording::new())
        .drain(100)
        .await
        .expect("a drain tick");
    let fired = effects(&pool).await;
    assert_eq!(fired.len(), 1, "the other worker fired the occurrence");
    let rearmed = tick(&pool).await;
    assert_eq!(rearmed.due_at(), next_grid(fired[0].fired_at));
    let left = state(&rearmed);
    let late = JobRelay::<Ticking, Recording>::new(pool.clone(), Recording::new(), &quick())
        .fire(&slow)
        .await
        .expect("answered");

    assert_eq!(late, FireOutcome::Superseded);
    assert_eq!(
        effects(&pool).await.len(),
        1,
        "the next occurrence did not fire early"
    );
    assert_eq!(
        state(&tick(&pool).await),
        left,
        "still armed for the next occurrence"
    );
}
