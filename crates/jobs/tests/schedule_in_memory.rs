//! The job rows [`ScheduleJobs`] writes over a memory database are the SQL transaction's: one row
//! per (kind, subject), scheduling the same pair again leaves one, and a transaction that rolls
//! back leaves none.

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use fundamental_core::Error as _;
use fundamental_core::model::SqlDb;
use fundamental_db::{
    DatabaseError, IsolationLevel, KeyedRepository as _, RepositoryTransactionAggregate,
};
use fundamental_jobs::{
    Cancelled, Held, JobError, JobId, JobKind, JobSubject, Rescheduled, ScheduleJobs, Scheduled,
    ScheduledJob,
};
use fundamental_macros::Variant;
use fundamental_sql::Repositories as _;
use fundamental_sql_memory::MemoryDatabase;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
enum Deadline {
    #[variant(value = "hold.lapse")]
    HoldLapse,
    #[variant(value = "pin.auto-close")]
    AutoClose,
}

impl JobKind for Deadline {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
enum Ticking {
    #[variant(value = "tick.two-seconds")]
    Tick,
}

impl JobKind for Ticking {
    fn every(&self) -> Option<Duration> {
        Some(Duration::from_secs(2))
    }
}

fn subject(name: &str) -> JobSubject {
    JobSubject::new(name).expect("a subject")
}

fn in_days(days: i64) -> DateTime<Utc> {
    Utc::now() + TimeDelta::days(days)
}

async fn schedule(
    db: &MemoryDatabase,
    kind: Deadline,
    name: &str,
    due: DateTime<Utc>,
) -> Result<Scheduled, JobError> {
    let subject = subject(name);
    db.transaction(IsolationLevel::Serializable, async |tx| {
        tx.schedule(kind, &subject, due).await
    })
    .await
}

/// Schedules a job that did not exist.
async fn created(db: &MemoryDatabase, kind: Deadline, name: &str, due: DateTime<Utc>) {
    assert_eq!(
        schedule(db, kind, name, due).await.expect("scheduled"),
        Scheduled::Created
    );
}

async fn stored(db: &MemoryDatabase, kind: Deadline, name: &str) -> Option<ScheduledJob> {
    db.repository::<ScheduledJob>()
        .find(&JobId::of(kind, &subject(name)).as_uuid())
        .await
        .expect("the store answers")
}

async fn count(db: &MemoryDatabase) -> u64 {
    db.transaction(IsolationLevel::Serializable, async |tx| {
        RepositoryTransactionAggregate::<ScheduledJob, SqlDb>::count(tx).await
    })
    .await
    .map_err(|error: DatabaseError| error.error_code())
    .expect("the store answers")
}

#[tokio::test]
async fn scheduling_creates_a_pending_job_of_the_kind_about_the_subject() {
    let db = MemoryDatabase::new();
    let due = in_days(2);

    let outcome = schedule(&db, Deadline::HoldLapse, "hold/1", due).await;

    assert_eq!(outcome.expect("scheduled"), Scheduled::Created);
    let job = stored(&db, Deadline::HoldLapse, "hold/1")
        .await
        .expect("the job");
    assert_eq!(job.kind(), "hold.lapse");
    assert_eq!(job.subject(), "hold/1");
    assert_eq!(job.fired_at(), None);
    assert_eq!(job.next_attempt_at(), job.due_at());
}

#[tokio::test]
async fn scheduling_the_same_job_twice_leaves_one_row() {
    let db = MemoryDatabase::new();
    let due = in_days(2);

    let first = schedule(&db, Deadline::HoldLapse, "hold/1", due).await;
    let second = schedule(&db, Deadline::HoldLapse, "hold/1", due).await;

    assert_eq!(first.expect("scheduled"), Scheduled::Created);
    assert_eq!(second.expect("scheduled"), Scheduled::Unchanged);
    assert_eq!(count(&db).await, 1);
}

#[tokio::test]
async fn one_subject_holds_one_job_per_kind_and_two_subjects_two_jobs() {
    let db = MemoryDatabase::new();
    let due = in_days(2);

    created(&db, Deadline::HoldLapse, "hold/1", due).await;
    created(&db, Deadline::AutoClose, "hold/1", due).await;
    created(&db, Deadline::HoldLapse, "hold/2", due).await;

    assert_eq!(count(&db).await, 3);
}

#[tokio::test]
async fn scheduling_at_a_new_due_time_moves_the_pending_job() {
    let db = MemoryDatabase::new();
    created(&db, Deadline::HoldLapse, "hold/1", in_days(2)).await;
    let from = stored(&db, Deadline::HoldLapse, "hold/1")
        .await
        .expect("the job")
        .due_at();

    let moved = schedule(&db, Deadline::HoldLapse, "hold/1", in_days(3)).await;

    assert_eq!(moved.expect("moved"), Scheduled::Moved { from });
    let job = stored(&db, Deadline::HoldLapse, "hold/1")
        .await
        .expect("the job");
    assert!(job.due_at() > from);
    assert_eq!(job.next_attempt_at(), job.due_at());
    assert_eq!(count(&db).await, 1);
}

#[tokio::test]
async fn a_transaction_that_rolls_back_leaves_no_job() {
    let db = MemoryDatabase::new();
    let subject = subject("hold/1");

    let outcome: Result<(), JobError> = db
        .transaction(IsolationLevel::Serializable, async |tx| {
            let _scheduled = tx
                .schedule(Deadline::HoldLapse, &subject, in_days(2))
                .await?;
            Err(JobError::Contended {
                kind: "hold.lapse".to_owned(),
            })
        })
        .await;

    assert!(outcome.is_err());
    assert_eq!(count(&db).await, 0);
}

#[tokio::test]
async fn a_due_time_older_than_the_retention_window_is_refused() {
    let db = MemoryDatabase::new();

    let outcome = schedule(&db, Deadline::HoldLapse, "hold/1", in_days(-365)).await;

    let refused = outcome.expect_err("refused");
    assert!(matches!(refused, JobError::DueOutOfRange { .. }));
    assert_eq!(refused.error_code(), "JOBS_003");
    assert_eq!(count(&db).await, 0);
}

#[tokio::test]
async fn a_repeating_kind_is_refused_before_anything_is_written() {
    let db = MemoryDatabase::new();
    let subject = subject("tick/1");

    let outcome: Result<Scheduled, JobError> = db
        .transaction(IsolationLevel::Serializable, async |tx| {
            tx.schedule(Ticking::Tick, &subject, in_days(2)).await
        })
        .await;

    assert_repeating_refused(outcome.expect_err("refused"));
    assert_eq!(count(&db).await, 0);
}

#[tokio::test]
async fn a_repeating_kind_is_neither_moved_nor_cancelled() {
    let db = MemoryDatabase::new();
    let subject = subject("tick/1");

    let moved: Result<Rescheduled, JobError> = db
        .transaction(IsolationLevel::Serializable, async |tx| {
            tx.reschedule(Ticking::Tick, &subject, in_days(2)).await
        })
        .await;
    let cancelled: Result<Cancelled, JobError> = db
        .transaction(IsolationLevel::Serializable, async |tx| {
            tx.cancel(Ticking::Tick, &subject).await
        })
        .await;

    assert_repeating_refused(moved.expect_err("refused"));
    assert_repeating_refused(cancelled.expect_err("refused"));
}

fn assert_repeating_refused(refused: JobError) {
    assert!(matches!(refused, JobError::RepeatingKind { .. }));
    assert_eq!(refused.error_code(), "JOBS_025");
}

#[tokio::test]
async fn a_pending_job_is_rescheduled_and_a_missing_one_is_not() {
    let db = MemoryDatabase::new();
    created(&db, Deadline::HoldLapse, "hold/1", in_days(2)).await;
    let (first, missing) = (subject("hold/1"), subject("hold/2"));

    let (moved, absent) = db
        .transaction(IsolationLevel::Serializable, async |tx| {
            let moved = tx
                .reschedule(Deadline::HoldLapse, &first, in_days(5))
                .await?;
            let absent = tx
                .reschedule(Deadline::HoldLapse, &missing, in_days(5))
                .await?;
            Ok::<_, JobError>((moved, absent))
        })
        .await
        .expect("rescheduled");

    assert_eq!(moved, Rescheduled::Moved);
    assert_eq!(absent, Rescheduled::NotPending);
}

#[tokio::test]
async fn a_pending_job_is_cancelled_once() {
    let db = MemoryDatabase::new();
    created(&db, Deadline::HoldLapse, "hold/1", in_days(2)).await;
    let name = subject("hold/1");

    let (first, second) = db
        .transaction(IsolationLevel::Serializable, async |tx| {
            let first = tx.cancel(Deadline::HoldLapse, &name).await?;
            let second = tx.cancel(Deadline::HoldLapse, &name).await?;
            Ok::<_, JobError>((first, second))
        })
        .await
        .expect("cancelled");

    assert_eq!(first, Cancelled::Removed);
    assert_eq!(second, Cancelled::NotPending);
    assert_eq!(count(&db).await, 0);
}

#[tokio::test]
async fn a_held_job_says_whether_it_is_due() {
    let db = MemoryDatabase::new();
    created(&db, Deadline::HoldLapse, "hold/1", in_days(2)).await;
    let (name, other) = (subject("hold/1"), subject("hold/2"));

    let (pending, absent) = db
        .transaction(IsolationLevel::Serializable, async |tx| {
            let pending = tx.hold(Deadline::HoldLapse, &name).await?;
            let absent = tx.hold(Deadline::HoldLapse, &other).await?;
            Ok::<_, JobError>((pending, absent))
        })
        .await
        .expect("held");

    assert!(matches!(pending, Held::Pending { .. }));
    assert!(matches!(absent, Held::NotPending { .. }));
}

#[tokio::test]
async fn a_held_job_past_its_due_time_is_due() {
    let db = MemoryDatabase::new();
    let due = Utc::now() - TimeDelta::minutes(5);
    created(&db, Deadline::HoldLapse, "hold/1", due).await;
    let name = subject("hold/1");

    let held = db
        .transaction(IsolationLevel::Serializable, async |tx| {
            tx.hold(Deadline::HoldLapse, &name).await
        })
        .await
        .expect("held");

    assert!(matches!(held, Held::Due { .. }));
}
