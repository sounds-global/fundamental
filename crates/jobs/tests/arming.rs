//! Arming the repeating jobs a drain serves: one row per repeating kind, due on its grid, never
//! moved later, never touching a kind the drain does not serve.

mod support;

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use fundamental_db::{KeyedRepository, RepositoryAggregate};
use fundamental_jobs::{JobId, JobKind, JobSubject, JobsDrain, ScheduledJob};
use fundamental_macros::Variant;
use fundamental_sql::SqlPool;
use support::{Recording, count_jobs, database_now, quick, schedule_created_at, subject};
use tracing_test::traced_test;

/// A one-shot kind beside a kind that repeats every minute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
enum Cadence {
    #[variant(value = "cadence.once")]
    Once,
    #[variant(value = "cadence.tick")]
    Tick,
}

impl JobKind for Cadence {
    fn every(&self) -> Option<Duration> {
        match self {
            Self::Once => None,
            Self::Tick => Some(Duration::from_secs(60)),
        }
    }
}

/// A repeating kind another app serves on the same table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
enum Neighbour {
    #[variant(value = "neighbour.once")]
    Once,
    #[variant(value = "neighbour.tick")]
    Tick,
}

impl JobKind for Neighbour {
    fn every(&self) -> Option<Duration> {
        match self {
            Self::Once => None,
            Self::Tick => Some(Duration::from_secs(60)),
        }
    }
}

/// The kind `cadence.tick` after its interval was lengthened from a minute to an hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
enum Lengthened {
    #[variant(value = "cadence.tick")]
    Tick,
}

impl JobKind for Lengthened {
    fn every(&self) -> Option<Duration> {
        Some(Duration::from_secs(3600))
    }
}

fn drain(pool: &SqlPool) -> JobsDrain<Cadence, Recording> {
    JobsDrain::new(pool.clone(), Recording::new(), quick()).expect("a drain")
}

/// The reserved subject of the repeating kind `kind`: its own stored name.
fn reserved(kind: impl JobKind) -> JobSubject {
    subject(kind.value())
}

/// The stored job of `kind` about its reserved subject.
async fn stored(pool: &SqlPool, kind: impl JobKind + Copy) -> Option<ScheduledJob> {
    pool.repository::<ScheduledJob>()
        .find(&JobId::of(kind, &reserved(kind)).as_uuid())
        .await
        .expect("read the job")
}

async fn row(pool: &SqlPool, kind: impl JobKind + Copy) -> ScheduledJob {
    stored(pool, kind).await.expect("the job is stored")
}

/// Asserts that `due` lies on the one-minute grid, after `before` and within one minute of
/// `after`: the next occurrence after the database's clock somewhere between the two.
fn assert_next_grid_instant(due: DateTime<Utc>, before: DateTime<Utc>, after: DateTime<Utc>) {
    assert_eq!(due.timestamp() % 60, 0, "{due} is on the grid");
    assert_eq!(due.timestamp_subsec_nanos(), 0);
    assert!(due > before, "{due} is after {before}");
    assert!(
        due <= after + TimeDelta::seconds(60),
        "{due} is within one interval of {after}"
    );
}

#[tokio::test]
#[traced_test]
async fn arming_with_no_row_creates_one_due_at_the_next_grid_instant() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let before = database_now(&pool).await;

    drain(&pool).arm_repeating().await.expect("armed");

    let after = database_now(&pool).await;
    let job = row(&pool, Cadence::Tick).await;
    assert_eq!(job.subject(), "cadence.tick");
    assert_eq!(job.fired_at(), None);
    assert_eq!(job.attempts(), 0);
    assert_next_grid_instant(job.due_at(), before, after);
    assert_eq!(job.next_attempt_at(), job.due_at());
    assert_eq!(count_jobs(&pool).await, 1, "the one-shot kind gets no row");
    assert!(logs_contain("repeating job created"));
    assert!(logs_contain("job=\"cadence.tick\"") || logs_contain("job=cadence.tick"));
    assert!(logs_contain("interval_secs=60"));
}

#[tokio::test]
#[traced_test]
async fn arming_a_row_due_later_pulls_it_earlier_and_arming_again_changes_nothing() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let later = database_now(&pool).await + TimeDelta::hours(1);
    schedule_created_at(&pool, Cadence::Tick, &reserved(Cadence::Tick), later).await;
    let stored_due = row(&pool, Cadence::Tick).await.due_at();
    let before = database_now(&pool).await;

    drain(&pool).arm_repeating().await.expect("armed");

    let after = database_now(&pool).await;
    let pulled = row(&pool, Cadence::Tick).await;
    assert_next_grid_instant(pulled.due_at(), before, after);
    assert!(pulled.due_at() < later);
    assert!(logs_contain("repeating job pulled earlier"));
    assert!(logs_contain(&format!("from={stored_due}")));
    assert!(logs_contain(&format!("due={}", pulled.due_at())));
    assert!(logs_contain("interval_secs=60"));

    drain(&pool).arm_repeating().await.expect("armed again");
    let again = row(&pool, Cadence::Tick).await;
    assert_eq!(again, pulled, "the second arming changed nothing");
    assert!(logs_contain("repeating job left as it was"));
    assert_eq!(count_jobs(&pool).await, 1);
}

#[tokio::test]
async fn arming_never_moves_a_row_later() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let overdue = database_now(&pool).await - TimeDelta::hours(1);
    schedule_created_at(&pool, Cadence::Tick, &reserved(Cadence::Tick), overdue).await;
    let stored_before = row(&pool, Cadence::Tick).await;

    drain(&pool).arm_repeating().await.expect("armed");

    let kept = row(&pool, Cadence::Tick).await;
    assert_eq!(
        kept.due_at(),
        stored_before.due_at(),
        "the due time is kept"
    );
    assert_eq!(kept, stored_before);
}

#[tokio::test]
async fn lengthening_a_kinds_interval_keeps_the_due_time_of_its_pending_row() {
    let (_schema, pool) = support::schema_with_jobs().await;
    // The next instant of the one-minute grid, as the shorter interval had armed it.
    drain(&pool)
        .arm_repeating()
        .await
        .expect("armed by the minute");
    let by_the_minute = row(&pool, Cadence::Tick).await;
    let hourly: JobsDrain<Lengthened, Recording> =
        JobsDrain::new(pool.clone(), Recording::new(), quick()).expect("a drain");

    hourly.arm_repeating().await.expect("armed by the hour");

    let kept = row(&pool, Lengthened::Tick).await;
    assert_eq!(
        kept.due_at(),
        by_the_minute.due_at(),
        "the due time is kept"
    );
    assert_eq!(kept, by_the_minute);
}

#[tokio::test]
#[traced_test]
async fn arming_a_fired_record_clears_the_mark_and_arms_it() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let fired_due = database_now(&pool).await - TimeDelta::hours(2);
    schedule_created_at(&pool, Cadence::Tick, &reserved(Cadence::Tick), fired_due).await;
    pool.execute(
        "UPDATE fundamental_jobs SET fired_at = due_at, attempts = 3, last_error = 'X_001'",
    )
    .await
    .expect("mark it fired");
    let fired_at = row(&pool, Cadence::Tick)
        .await
        .fired_at()
        .expect("it is marked fired");
    let before = database_now(&pool).await;

    drain(&pool).arm_repeating().await.expect("armed");

    let after = database_now(&pool).await;
    let job = row(&pool, Cadence::Tick).await;
    assert_eq!(job.fired_at(), None, "the fired mark is cleared");
    assert_eq!(job.attempts(), 0);
    assert_eq!(job.last_error(), None);
    assert_next_grid_instant(job.due_at(), before, after);
    assert!(logs_contain("repeating job re-armed from a fired record"));
    assert!(logs_contain(&format!("fired_at={fired_at}")));
    assert!(logs_contain(&format!("due={}", job.due_at())));
    assert!(logs_contain("interval_secs=60"));
}

#[tokio::test]
async fn two_armings_at_once_leave_one_row() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let (first, second) = (drain(&pool), drain(&pool));

    let (one, other) = tokio::join!(first.arm_repeating(), second.arm_repeating());

    one.expect("the first armed");
    other.expect("the second armed");
    assert_eq!(count_jobs(&pool).await, 1);
    let job = row(&pool, Cadence::Tick).await;
    assert_eq!(job.due_at().timestamp() % 60, 0);
}

#[tokio::test]
async fn many_armings_at_once_converge_on_one_row() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let drains: Vec<_> = (0..8).map(|_| drain(&pool)).collect();

    let armed = futures::future::join_all(drains.iter().map(JobsDrain::arm_repeating)).await;

    for result in armed {
        result.expect("every arming finished");
    }
    assert_eq!(count_jobs(&pool).await, 1);
    assert_eq!(row(&pool, Cadence::Tick).await.due_at().timestamp() % 60, 0);
}

#[tokio::test]
async fn arming_leaves_a_repeating_kind_the_drain_does_not_serve_untouched() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let neighbour_due = database_now(&pool).await + TimeDelta::hours(5);
    schedule_created_at(
        &pool,
        Neighbour::Tick,
        &reserved(Neighbour::Tick),
        neighbour_due,
    )
    .await;
    let neighbour = row(&pool, Neighbour::Tick).await;
    schedule_created_at(&pool, Neighbour::Once, &subject("invoice-1"), neighbour_due).await;
    let one_shot = pool
        .repository::<ScheduledJob>()
        .find(&JobId::of(Neighbour::Once, &subject("invoice-1")).as_uuid())
        .await
        .expect("read the job")
        .expect("the one-shot job is stored");

    drain(&pool).arm_repeating().await.expect("armed");

    assert_eq!(
        row(&pool, Neighbour::Tick).await,
        neighbour,
        "not served, not touched"
    );
    let one_shot_after = pool
        .repository::<ScheduledJob>()
        .find(&JobId::of(Neighbour::Once, &subject("invoice-1")).as_uuid())
        .await
        .expect("read the job");
    assert_eq!(
        one_shot_after,
        Some(one_shot),
        "a one-shot row is untouched"
    );
    assert!(stored(&pool, Cadence::Once).await.is_none());
    assert_eq!(count_jobs(&pool).await, 3);
}

#[tokio::test]
async fn arming_cannot_delay_a_job_whatever_it_finds() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let soon = database_now(&pool).await + TimeDelta::seconds(1);
    schedule_created_at(&pool, Cadence::Tick, &reserved(Cadence::Tick), soon).await;

    for _ in 0..3 {
        drain(&pool).arm_repeating().await.expect("armed");
        assert!(row(&pool, Cadence::Tick).await.due_at() <= soon);
    }
}

#[tokio::test]
async fn a_drain_with_no_repeating_kind_arms_nothing() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let plain: JobsDrain<support::Deadline, Recording> =
        JobsDrain::new(pool.clone(), Recording::new(), quick()).expect("a drain");

    plain.arm_repeating().await.expect("armed");

    assert_eq!(count_jobs(&pool).await, 0);
    assert_eq!(
        RepositoryAggregate::count(&pool.repository::<ScheduledJob>())
            .await
            .expect("count"),
        0
    );
}
