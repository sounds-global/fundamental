//! A job declared as a `#[job]` function and mounted with `mount_jobs!` fires as an enum-based
//! job does: once when it falls due, with the same verdicts, beside enum-based kinds on one
//! surface, and scheduled by its marker in the caller's transaction.

mod support;

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::time::Duration;

use chrono::TimeDelta;
use fundamental_core::{AnyError, Error as _, Variant};
use fundamental_db::{IsolationLevel, KeyedRepository, RepositoryTransaction};
use fundamental_jobs::{
    Cancelled, Fire, FiringJob, JobContext, JobError, JobId, JobKind, JobMounts, JobSubject,
    JobsDrain, JobsSettings, JobsSurface, MountedJobsDrain, Rescheduled, ScheduleJobs, Scheduled,
    ScheduledJob,
};
use fundamental_macros::{job, mount_jobs};
use fundamental_runtime::{OutboxDrain, Surface};
use fundamental_sql::SqlPool;
use support::{
    Deadline, Effect, HandlerRefused, Recording, Step, Ticking, count_jobs, database_now,
    drain_until_idle, effects, quick, schedule, schema_with_jobs, subject, unserved_errors,
};
use tokio::time::sleep;
use tracing_test::traced_test;
use uuid::Uuid;

/// The application's state: what its job functions answer, and how often they refuse first.
struct App {
    sequence: AtomicI64,
    refusals: AtomicU32,
    steps: Mutex<VecDeque<Step>>,
}

impl App {
    fn scripted(steps: impl IntoIterator<Item = Step>) -> Self {
        Self {
            sequence: AtomicI64::new(0),
            refusals: AtomicU32::new(0),
            steps: Mutex::new(steps.into_iter().collect()),
        }
    }

    fn refusing(times: u32) -> Self {
        Self {
            refusals: AtomicU32::new(times),
            ..Self::scripted([])
        }
    }

    fn done() -> Self {
        Self::scripted([])
    }
}

/// Records the attempt as an [`Effect`] in the firing transaction, then answers the next
/// scripted verdict; refuses first while the state has refusals left.
async fn record<K: JobKind>(
    mut ctx: JobContext<'_, App>,
    job: &FiringJob<K>,
) -> Result<Fire, AnyError> {
    let app = ctx.state();
    if app
        .refusals
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
            left.checked_sub(1)
        })
        .is_ok()
    {
        return Err(AnyError::new(HandlerRefused::Refused));
    }
    let effect = Effect {
        id: Uuid::new_v4(),
        kind: job.kind.value().to_owned(),
        subject: job.subject.as_str().to_owned(),
        due_at: job.due_at,
        fired_at: job.fired_at,
        sequence: app.sequence.fetch_add(1, Ordering::SeqCst),
    };
    RepositoryTransaction::insert(ctx.tx(), &effect)
        .await
        .map_err(AnyError::new)?;
    let step = app
        .steps
        .lock()
        .map(|mut steps| steps.pop_front())
        .expect("the script lock")
        .unwrap_or(Step::Done);
    Ok(match step {
        Step::Done => Fire::Done,
        Step::PostponeBy(span) => Fire::NotBefore(job.fired_at + span),
        Step::PostponeFromDue(span) => Fire::NotBefore(job.due_at + span),
        Step::Defer | Step::DeferAfter(_) => Fire::Defer,
    })
}

#[job]
async fn lapse_hold(
    ctx: JobContext<'_, App>,
    job: &FiringJob<LapseHold>,
) -> Result<Fire, AnyError> {
    record(ctx, job).await
}

#[job(name = "invoice.reminder")]
async fn remind(ctx: JobContext<'_, App>, job: &FiringJob<Remind>) -> Result<Fire, AnyError> {
    record(ctx, job).await
}

/// A second function claiming `lapse_hold`'s name.
#[job(name = "lapse_hold")]
async fn lapse_hold_again(
    ctx: JobContext<'_, App>,
    job: &FiringJob<LapseHoldAgain>,
) -> Result<Fire, AnyError> {
    record(ctx, job).await
}

/// A function claiming the name of the enum-based [`Deadline::HoldLapse`].
#[job(name = "hold.lapse")]
async fn lapse_as_the_enum_does(
    ctx: JobContext<'_, App>,
    job: &FiringJob<LapseAsTheEnumDoes>,
) -> Result<Fire, AnyError> {
    record(ctx, job).await
}

/// Repeats every second, mounted by hand in the tests that fire it.
#[job(name = "second.tick", every = "1s")]
async fn second_tick(
    ctx: JobContext<'_, App>,
    job: &FiringJob<SecondTick>,
) -> Result<Fire, AnyError> {
    record(ctx, job).await
}

mount_jobs! { LapseHold, Remind }

/// A drain firing the mounted jobs with `app`, on one-second leases and a two-second defer.
fn drain(pool: &SqlPool, app: App) -> MountedJobsDrain {
    JobsDrain::mounting(pool.clone(), register_jobs(JobMounts::new(app)), settings())
        .expect("a drain")
}

fn settings() -> JobsSettings {
    JobsSettings {
        defer_secs: 2,
        ..quick()
    }
}

async fn row<K: JobKind>(pool: &SqlPool, kind: K, subject: &JobSubject) -> Option<ScheduledJob> {
    pool.repository::<ScheduledJob>()
        .find(&JobId::of(kind, subject).as_uuid())
        .await
        .expect("read the job")
}

#[tokio::test]
async fn a_mounted_job_function_is_fired_by_the_surface_when_it_falls_due() {
    let (_schema, pool) = schema_with_jobs().await;
    let surface = JobsSurface::mounting(
        "jobs",
        pool.clone(),
        register_jobs(JobMounts::new(App::done())),
        JobsSettings {
            poll_interval_ms: 100,
            ..quick()
        },
    )
    .expect("a surface");
    let guard = Box::new(surface).start().await.expect("started");

    schedule(
        &pool,
        LapseHold,
        &subject("hold/1"),
        TimeDelta::milliseconds(300),
    )
    .await;

    let mut fired = Vec::new();
    for _ in 0..50 {
        fired = effects(&pool).await;
        if !fired.is_empty() {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    guard.stop().await.expect("a clean stop");

    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].kind, "lapse_hold");
    assert_eq!(fired[0].subject, "hold/1");
    assert!(fired[0].fired_at >= fired[0].due_at);
}

#[tokio::test]
async fn a_job_function_that_answers_done_is_fired_once() {
    let (_schema, pool) = schema_with_jobs().await;
    let hold = subject("hold/1");
    schedule(&pool, LapseHold, &hold, -TimeDelta::seconds(1)).await;
    let drain = drain(&pool, App::done());

    drain_until_idle(&drain).await;
    drain_until_idle(&drain).await;

    assert_eq!(effects(&pool).await.len(), 1, "fired once");
    let fired = row(&pool, LapseHold, &hold).await.expect("the job");
    assert!(fired.fired_at().is_some());
}

#[tokio::test]
async fn a_job_function_that_answers_not_before_is_due_again_then() {
    let (_schema, pool) = schema_with_jobs().await;
    let hold = subject("hold/1");
    schedule(&pool, LapseHold, &hold, -TimeDelta::seconds(1)).await;
    let drain = drain(
        &pool,
        App::scripted([Step::PostponeBy(TimeDelta::hours(1))]),
    );

    drain.drain(100).await.expect("a drain tick");

    let postponing = effects(&pool).await;
    assert_eq!(
        postponing.len(),
        1,
        "the postponing attempt's writes commit"
    );
    let postponed = row(&pool, LapseHold, &hold).await.expect("the job");
    let new_due = postponing[0].fired_at + TimeDelta::hours(1);
    assert_eq!(postponed.fired_at(), None, "a postponed job is pending");
    assert_eq!(postponed.due_at(), new_due);
    assert_eq!(postponed.next_attempt_at(), new_due);
    assert_eq!(postponed.attempts(), 0);
    assert_eq!(postponed.last_error(), None);
}

#[tokio::test]
async fn a_job_function_that_defers_keeps_its_due_and_counts_no_failure() {
    let (_schema, pool) = schema_with_jobs().await;
    let hold = subject("hold/1");
    schedule(&pool, LapseHold, &hold, -TimeDelta::seconds(1)).await;
    let scheduled = row(&pool, LapseHold, &hold).await.expect("the job");
    let drain = drain(&pool, App::scripted([Step::Defer]));

    drain.drain(100).await.expect("a drain tick");

    let deferring = effects(&pool).await;
    assert_eq!(deferring.len(), 1, "the deferring attempt's writes commit");
    let deferred = row(&pool, LapseHold, &hold).await.expect("the job");
    assert_eq!(deferred.fired_at(), None);
    assert_eq!(deferred.due_at(), scheduled.due_at(), "the due time stays");
    assert_eq!(deferred.attempts(), 0, "and no failure is counted");
    assert_eq!(deferred.last_error(), None);
    assert!(
        deferred.next_attempt_at() > deferring[0].fired_at + TimeDelta::seconds(2) * 3 / 4,
        "asked again about one defer cadence later: {}",
        deferred.next_attempt_at()
    );
}

#[tokio::test]
async fn a_job_function_that_fails_leaves_the_job_pending_and_is_retried() {
    let (_schema, pool) = schema_with_jobs().await;
    let hold = subject("hold/1");
    schedule(&pool, LapseHold, &hold, -TimeDelta::seconds(1)).await;
    let drain = drain(&pool, App::refusing(1));

    drain_until_idle(&drain).await;

    let failed = row(&pool, LapseHold, &hold).await.expect("the job");
    assert_eq!(failed.attempts(), 1);
    assert_eq!(failed.fired_at(), None, "the job stays pending");
    let recorded = failed.last_error().expect("the failure is recorded");
    assert!(
        recorded.contains("JOBS_011") && recorded.contains("TEST_JOB_001"),
        "recorded by code: {recorded}"
    );
    assert!(
        effects(&pool).await.is_empty(),
        "the refused fire rolled back"
    );

    sleep(Duration::from_millis(1_300)).await;
    drain_until_idle(&drain).await;

    assert_eq!(effects(&pool).await.len(), 1, "retried after its backoff");
    let fired = row(&pool, LapseHold, &hold).await.expect("the job");
    assert!(fired.fired_at().is_some());
}

#[tokio::test]
async fn a_job_is_scheduled_moved_and_cancelled_by_its_marker_in_the_callers_transaction() {
    let (_schema, pool) = schema_with_jobs().await;
    let invoice = subject("invoice/1");
    let due = database_now(&pool).await + TimeDelta::hours(1);
    let later = due + TimeDelta::hours(1);

    // Opens its own transaction: the test is about scheduling by marker in the caller's
    // transaction, so it does not go through the support helper.
    let scheduled = pool
        .transaction(IsolationLevel::Serializable, async |tx| {
            tx.schedule(Remind, &invoice, due).await
        })
        .await
        .expect("scheduled");
    assert_eq!(scheduled, Scheduled::Created);
    let pending = row(&pool, Remind, &invoice).await.expect("the job");
    assert_eq!(pending.kind(), "invoice.reminder", "stored under its name");
    assert_eq!(pending.due_at(), due);

    let moved = pool
        .transaction(IsolationLevel::Serializable, async |tx| {
            tx.reschedule(Remind, &invoice, later).await
        })
        .await
        .expect("moved");
    assert_eq!(moved, Rescheduled::Moved);
    let pending = row(&pool, Remind, &invoice).await.expect("the job");
    assert_eq!(pending.due_at(), later);

    let cancelled = pool
        .transaction(IsolationLevel::Serializable, async |tx| {
            tx.cancel(Remind, &invoice).await
        })
        .await
        .expect("cancelled");
    assert_eq!(cancelled, Cancelled::Removed);
    assert_eq!(row(&pool, Remind, &invoice).await, None);
}

#[tokio::test]
async fn a_job_scheduled_in_a_transaction_that_rolls_back_is_never_pending() {
    let (_schema, pool) = schema_with_jobs().await;
    let invoice = subject("invoice/1");
    let due = database_now(&pool).await + TimeDelta::hours(1);

    // Opens its own transaction: the test makes the caller's transaction fail after it schedules.
    let abandoned: Result<(), JobError> = pool
        .transaction(IsolationLevel::Serializable, async |tx| {
            assert_eq!(
                tx.schedule(Remind, &invoice, due).await?,
                Scheduled::Created
            );
            Err(JobError::IdentityMismatch {
                job_id: "the caller's own change failed".to_owned(),
            })
        })
        .await;

    assert!(abandoned.is_err());
    assert_eq!(count_jobs(&pool).await, 0, "the job rolled back with it");
}

#[tokio::test]
async fn a_function_job_and_an_enum_job_fire_on_one_surface() {
    let (_schema, pool) = schema_with_jobs().await;
    schedule(
        &pool,
        Deadline::HoldLapse,
        &subject("hold/1"),
        -TimeDelta::seconds(1),
    )
    .await;
    schedule(&pool, LapseHold, &subject("hold/2"), -TimeDelta::seconds(1)).await;
    schedule(&pool, Remind, &subject("invoice/1"), -TimeDelta::seconds(1)).await;
    let surface = JobsSurface::<Deadline, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        JobsSettings {
            poll_interval_ms: 100,
            ..quick()
        },
    )
    .expect("a surface of enum-based kinds")
    .serving_mounted(register_jobs(JobMounts::new(App::done())))
    .expect("the same surface, also firing the mounted jobs");
    let guard = Box::new(surface).start().await.expect("started");

    let mut fired = Vec::new();
    for _ in 0..50 {
        fired = effects(&pool).await;
        if fired.len() >= 3 {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    guard.stop().await.expect("a clean stop");

    let mut fired: Vec<String> = fired.into_iter().map(|e| e.kind).collect();
    fired.sort();
    assert_eq!(
        fired,
        ["hold.lapse", "invoice.reminder", "lapse_hold"],
        "each style fired its own job once"
    );
}

#[tokio::test]
async fn a_repeating_job_function_is_armed_and_fired_on_a_surface_beside_a_repeating_enum_kind() {
    let (_schema, pool) = schema_with_jobs().await;
    let surface = JobsSurface::<Ticking, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        JobsSettings {
            poll_interval_ms: 100,
            ..quick()
        },
    )
    .expect("a surface of enum-based kinds")
    .serving_mounted(JobMounts::new(App::done()).mount::<SecondTick>())
    .expect("the same surface, also firing the repeating function");
    let guard = Box::new(surface).start().await.expect("started");

    let mut kinds = Vec::new();
    for _ in 0..80 {
        kinds = effects(&pool).await.into_iter().map(|e| e.kind).collect();
        if kinds.iter().any(|k| k == "second.tick") && kinds.iter().any(|k| k == "tick.two-seconds")
        {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    let armed = row(&pool, SecondTick, &subject("second.tick")).await;
    guard.stop().await.expect("a clean stop");

    assert!(kinds.iter().any(|k| k == "second.tick"), "{kinds:?}");
    assert!(kinds.iter().any(|k| k == "tick.two-seconds"), "{kinds:?}");
    assert_eq!(
        armed.expect("one row").fired_at(),
        None,
        "never a tombstone"
    );
}

#[tokio::test]
async fn scheduling_a_repeating_job_functions_marker_by_hand_is_refused() {
    let (_schema, pool) = schema_with_jobs().await;
    let due = database_now(&pool).await;

    let refused = pool
        .transaction(IsolationLevel::Serializable, async |tx| {
            tx.schedule(SecondTick, &subject("second.tick"), due).await
        })
        .await
        .expect_err("refused");

    assert_eq!(refused.error_code(), "JOBS_025");
    assert_eq!(count_jobs(&pool).await, 0);
}

#[tokio::test]
async fn a_drain_of_enum_based_kinds_also_fires_mounted_jobs() {
    let (_schema, pool) = schema_with_jobs().await;
    schedule(
        &pool,
        Deadline::HoldLapse,
        &subject("hold/1"),
        -TimeDelta::seconds(1),
    )
    .await;
    schedule(&pool, LapseHold, &subject("hold/2"), -TimeDelta::seconds(1)).await;
    let drain = JobsDrain::<Deadline, Recording>::new(pool.clone(), Recording::new(), quick())
        .expect("a drain")
        .serving_mounted(register_jobs(JobMounts::new(App::done())))
        .expect("the mounted jobs beside the enum-based kinds");

    drain_until_idle(&drain).await;

    let mut fired: Vec<String> = effects(&pool).await.into_iter().map(|e| e.kind).collect();
    fired.sort();
    assert_eq!(fired, ["hold.lapse", "lapse_hold"]);
}

#[tokio::test]
async fn a_drain_refuses_a_mounted_job_named_as_a_kind_it_serves() {
    let (_schema, pool) = schema_with_jobs().await;
    let drain = JobsDrain::<Deadline, Recording>::new(pool, Recording::new(), quick())
        .expect("a drain of enum-based kinds");

    let clash = drain
        .serving_mounted(JobMounts::new(App::done()).mount::<LapseAsTheEnumDoes>())
        .err()
        .expect("a function named as an enum-based kind is refused");

    assert_eq!(clash.error_code(), "JOBS_002");
    assert!(format!("{clash:?}").contains("served_twice"), "{clash:?}");
}

#[tokio::test]
#[traced_test]
async fn a_refused_mount_is_left_to_the_application_to_log() {
    let (_schema, pool) = schema_with_jobs().await;
    let two_functions = JobMounts::new(App::done())
        .mount::<LapseHold>()
        .mount::<LapseHoldAgain>();

    let _refused = JobsSurface::mounting("jobs", pool, two_functions, JobsSettings::default());

    assert!(!logs_contain("served_twice"));
}

#[tokio::test]
async fn a_drain_mounting_no_job_is_refused() {
    let (_schema, pool) = schema_with_jobs().await;

    let error = JobsDrain::mounting(pool, JobMounts::new(App::done()), quick())
        .err()
        .expect("refused");

    assert_eq!(error.error_code(), "JOBS_002");
    assert!(format!("{error:?}").contains("empty"), "{error:?}");
}

#[tokio::test]
async fn two_jobs_of_one_name_are_refused_when_the_surface_is_built() {
    let (_schema, pool) = schema_with_jobs().await;
    let two_functions = JobMounts::new(App::done())
        .mount::<LapseHold>()
        .mount::<LapseHoldAgain>();
    let mounted_twice = JobMounts::new(App::done())
        .mount::<LapseHold>()
        .mount::<LapseHold>();
    let an_enum_kind = JobMounts::new(App::done()).mount::<LapseAsTheEnumDoes>();

    let refusals = [
        JobsSurface::mounting("jobs", pool.clone(), two_functions, JobsSettings::default())
            .err()
            .expect("two functions of one name are refused"),
        JobsSurface::mounting("jobs", pool.clone(), mounted_twice, JobsSettings::default())
            .err()
            .expect("a job mounted twice is refused"),
        JobsSurface::<Deadline, Recording>::new(
            "jobs",
            pool.clone(),
            Recording::new(),
            JobsSettings::default(),
        )
        .expect("a surface")
        .serving_mounted(an_enum_kind)
        .err()
        .expect("a function named as an enum-based kind is refused"),
    ];

    for error in refusals {
        assert_eq!(error.error_code(), "JOBS_002");
        assert_eq!(error.http_status_code(), 500);
        assert!(matches!(error, JobError::InvalidKinds { .. }), "{error:?}");
        assert!(format!("{error:?}").contains("served_twice"), "{error:?}");
    }
}

#[tokio::test]
async fn a_surface_mounting_no_job_is_refused() {
    let (_schema, pool) = schema_with_jobs().await;

    let error = JobsSurface::mounting(
        "jobs",
        pool,
        JobMounts::new(App::done()),
        JobsSettings::default(),
    )
    .err()
    .expect("refused");

    assert_eq!(error.error_code(), "JOBS_002");
    assert!(format!("{error:?}").contains("empty"), "{error:?}");
}

#[tokio::test]
async fn a_job_function_is_tested_by_constructing_its_context() {
    let (_schema, pool) = schema_with_jobs().await;
    let app = App::scripted([Step::Defer]);
    let due_at = database_now(&pool).await;
    let job = FiringJob {
        kind: LapseHold,
        subject: subject("hold/1"),
        due_at,
        fired_at: due_at,
        failed_attempts: 0,
    };
    let (app, job) = (&app, &job);

    let verdict: Result<Fire, JobError> = pool
        .transaction(IsolationLevel::RepeatableRead, async |tx| {
            lapse_hold(JobContext::new(tx, app), job)
                .await
                .map_err(|cause| JobError::HandlerFailed {
                    kind: LapseHold.value().to_owned(),
                    handler_code: cause.get().error_code().to_owned(),
                    cause,
                })
        })
        .await;

    assert_eq!(verdict.expect("the function answered"), Fire::Defer);
    let written = effects(&pool).await;
    assert_eq!(
        written.len(),
        1,
        "it wrote through the context's transaction"
    );
    assert_eq!(written[0].subject, "hold/1");
    assert_eq!(
        count_jobs(&pool).await,
        0,
        "no surface and no job row took part"
    );
}

#[tokio::test]
#[traced_test]
async fn a_fired_job_function_is_logged_under_its_name() {
    let (_schema, pool) = schema_with_jobs().await;
    schedule(&pool, Remind, &subject("invoice/1"), -TimeDelta::seconds(1)).await;
    let drain = drain(&pool, App::done());

    drain_until_idle(&drain).await;

    assert!(logs_contain("job mounted job=\"invoice.reminder\""));
    assert!(logs_contain("jobs.function{job=\"invoice.reminder\""));
    assert!(logs_contain("job function called job=\"invoice.reminder\""));
    assert!(!logs_contain("jobs.function{job=\"lapse_hold\""));
}

#[tokio::test]
#[traced_test]
async fn a_surface_of_mounted_jobs_logs_an_error_for_the_pending_kinds_it_does_not_serve() {
    let (_schema, pool) = schema_with_jobs().await;
    let far = TimeDelta::hours(1);
    schedule(&pool, Deadline::HoldLapse, &subject("hold/1"), far).await;
    schedule(&pool, LapseHold, &subject("hold/2"), far).await;
    schedule(&pool, Remind, &subject("invoice/1"), far).await;
    let surface = JobsSurface::mounting(
        "jobs",
        pool.clone(),
        register_jobs(JobMounts::new(App::done())),
        quick(),
    )
    .expect("a surface of mounted jobs");

    let guard = Box::new(surface)
        .start()
        .await
        .expect("started all the same");
    guard.stop().await.expect("a clean stop");

    logs_assert(unserved_errors(1));
    assert!(logs_contain("counts={\"hold.lapse\": 1}"));
}
