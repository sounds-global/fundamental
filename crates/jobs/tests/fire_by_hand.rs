//! A mounted job is fired once by hand, by its name, with no surface running: through the
//! `jobs:` command an application lists, and through the claim and the fire the surface uses.

mod support;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::TimeDelta;
use fundamental_command::{CommandArgs, CommandRunner};
use fundamental_core::{AnyError, Error as _, Variant as _};
use fundamental_db::{KeyedRepository, RepositoryTransaction};
use fundamental_jobs::{
    Fire, FireOutcome, FiringJob, JobContext, JobError, JobId, JobKind, JobMounts, JobSubject,
    JobsContext, JobsDrain, ManualJobs, Scheduled, ScheduledJob, jobs_command,
};
use fundamental_macros::{Variant, job, mount_jobs};
use fundamental_runtime::OutboxDrain;
use fundamental_sql::SqlPool;
use support::{
    Deadline, Effect, HandlerRefused, Recording, Ticking, count_jobs, database_now, effects, quick,
    schedule, schedule_at, schema_with_jobs, subject,
};
use tracing_test::traced_test;
use uuid::Uuid;

/// The application's state: whether its job functions refuse.
struct App {
    refuse: AtomicBool,
}

impl App {
    fn done() -> Self {
        Self {
            refuse: AtomicBool::new(false),
        }
    }

    fn refusing() -> Self {
        Self {
            refuse: AtomicBool::new(true),
        }
    }
}

/// Records the fire as an [`Effect`] in the firing transaction, unless the state refuses.
async fn record<K: JobKind>(
    mut ctx: JobContext<'_, App>,
    job: &FiringJob<K>,
) -> Result<Fire, AnyError> {
    if ctx.state().refuse.load(Ordering::SeqCst) {
        return Err(AnyError::new(HandlerRefused::Refused));
    }
    let effect = Effect {
        id: Uuid::new_v4(),
        kind: job.kind.value().to_owned(),
        subject: job.subject.as_str().to_owned(),
        due_at: job.due_at,
        fired_at: job.fired_at,
        sequence: 0,
    };
    RepositoryTransaction::insert(ctx.tx(), &effect)
        .await
        .map_err(AnyError::new)?;
    Ok(Fire::Done)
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

mount_jobs! { LapseHold, Remind }

/// What an application's commands binary builds: a context that holds the jobs it mounts.
struct Commands {
    jobs: ManualJobs,
}

impl JobsContext for Commands {
    fn jobs(&self) -> &ManualJobs {
        &self.jobs
    }
}

fn commands(pool: &SqlPool, app: App) -> Commands {
    Commands {
        jobs: ManualJobs::mounting(pool.clone(), register_jobs(JobMounts::new(app)), quick())
            .expect("the mounted jobs"),
    }
}

fn args(args: &[&str]) -> CommandArgs {
    CommandArgs::new(args.iter().map(|arg| (*arg).to_owned()))
}

async fn row(pool: &SqlPool, name: &str, subject: &JobSubject) -> Option<ScheduledJob> {
    pool.repository::<ScheduledJob>()
        .find(&job_id(name, subject))
        .await
        .expect("read the job")
}

/// The stored id of the job `name` about `subject`, which derives from the two.
fn job_id(name: &str, subject: &JobSubject) -> Uuid {
    match name {
        "lapse_hold" => JobId::of(LapseHold, subject).as_uuid(),
        _ => JobId::of(Remind, subject).as_uuid(),
    }
}

#[tokio::test]
async fn the_jobs_command_fires_a_mounted_job_once_with_no_surface_running() {
    let (_schema, pool) = schema_with_jobs().await;
    let app = commands(&pool, App::done());
    let runner = CommandRunner::new().register(jobs_command());

    runner
        .run("jobs:lapse_hold", &app, args(&["--subject", "hold/1"]))
        .await
        .expect("fired");

    let fired = effects(&pool).await;
    assert_eq!(fired.len(), 1, "fired once");
    assert_eq!(fired[0].kind, "lapse_hold");
    assert_eq!(fired[0].subject, "hold/1");
    let job = row(&pool, "lapse_hold", &subject("hold/1"))
        .await
        .expect("the job");
    assert!(job.fired_at().is_some(), "it carries its fired mark");
}

#[tokio::test]
async fn the_jobs_command_serves_every_mounted_job_through_one_listed_entry() {
    let (_schema, pool) = schema_with_jobs().await;
    let app = commands(&pool, App::done());
    let runner = CommandRunner::new().register(jobs_command());

    runner
        .run(
            "jobs:invoice.reminder",
            &app,
            args(&["--subject=invoice/7"]),
        )
        .await
        .expect("fired");

    assert_eq!(
        runner.addresses().expect("one entry"),
        ["jobs:*"],
        "no command per job is registered"
    );
    let fired = effects(&pool).await;
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].kind, "invoice.reminder");
    assert_eq!(fired[0].subject, "invoice/7");
}

#[tokio::test]
async fn an_unknown_job_name_is_refused_with_the_mounted_jobs() {
    let (_schema, pool) = schema_with_jobs().await;
    let app = commands(&pool, App::done());

    let refused = app
        .jobs()
        .fire("lapse_hodl", Some("hold/1"))
        .await
        .expect_err("not mounted");

    assert_eq!(refused.error_code(), "JOBS_016");
    assert!(
        matches!(
            &refused,
            JobError::NotMounted { name, mounted }
                if name == "lapse_hodl" && mounted == "lapse_hold, invoice.reminder"
        ),
        "{refused:?}"
    );
    assert!(
        refused
            .to_string()
            .contains("Mounted jobs: lapse_hold, invoice.reminder"),
        "{refused}"
    );
    assert_eq!(count_jobs(&pool).await, 0, "nothing was scheduled");
}

#[tokio::test]
async fn a_job_fired_without_a_subject_is_refused() {
    let (_schema, pool) = schema_with_jobs().await;
    let app = commands(&pool, App::done());
    let runner = CommandRunner::new().register(jobs_command());

    let refused = runner
        .run("jobs:lapse_hold", &app, args(&[]))
        .await
        .expect_err("no subject");

    assert_eq!(refused.error_code(), "JOBS_017");
    assert!(refused.to_string().contains("--subject <id>"), "{refused}");
    assert_eq!(count_jobs(&pool).await, 0, "nothing was scheduled");
    assert!(effects(&pool).await.is_empty());
}

#[tokio::test]
async fn a_subject_that_is_not_a_job_subject_is_refused() {
    let (_schema, pool) = schema_with_jobs().await;
    let app = commands(&pool, App::done());

    let refused = app
        .jobs()
        .fire("lapse_hold", Some("hold 1"))
        .await
        .expect_err("not a subject");

    assert_eq!(refused.error_code(), "JOBS_001");
    assert!(matches!(refused, JobError::InvalidSubject { .. }));
}

#[tokio::test]
async fn a_failing_job_reports_its_error_code_and_stays_pending() {
    let (_schema, pool) = schema_with_jobs().await;
    let app = commands(&pool, App::refusing());
    let runner = CommandRunner::new().register(jobs_command());

    let failed = runner
        .run("jobs:lapse_hold", &app, args(&["--subject", "hold/1"]))
        .await
        .expect_err("the job refused");

    assert_eq!(failed.error_code(), "JOBS_011");
    assert!(failed.to_string().contains("TEST_JOB_001"), "{failed}");
    assert_ne!(failed.exit_code(), 0, "the command exits non-zero");
    assert!(effects(&pool).await.is_empty(), "the fire rolled back");
    let pending = row(&pool, "lapse_hold", &subject("hold/1"))
        .await
        .expect("the job");
    assert_eq!(pending.fired_at(), None, "it stays pending");
    assert_eq!(pending.attempts(), 1, "with the failure counted");
    let recorded = pending.last_error().expect("and recorded");
    assert!(
        recorded.contains("JOBS_011") && recorded.contains("TEST_JOB_001"),
        "recorded by code, as the surface records it: {recorded}"
    );
}

#[tokio::test]
async fn a_failing_job_is_the_handler_failure_the_surface_would_answer() {
    let (_schema, pool) = schema_with_jobs().await;
    let app = commands(&pool, App::refusing());

    let failed = app
        .jobs()
        .fire("lapse_hold", Some("hold/1"))
        .await
        .expect_err("the job refused");

    assert_eq!(failed.error_code(), "JOBS_011");
    assert!(
        matches!(
            &failed,
            JobError::HandlerFailed { kind, handler_code, .. }
                if kind == "lapse_hold" && handler_code == "TEST_JOB_001"
        ),
        "{failed:?}"
    );
}

#[tokio::test]
async fn a_job_pending_for_later_is_pulled_forward_and_fired_now() {
    let (_schema, pool) = schema_with_jobs().await;
    let hold = subject("hold/1");
    schedule(&pool, LapseHold, &hold, TimeDelta::hours(1)).await;
    let app = commands(&pool, App::done());

    let outcome = app
        .jobs()
        .fire("lapse_hold", Some("hold/1"))
        .await
        .expect("fired");

    assert_eq!(outcome, FireOutcome::Fired);
    assert_eq!(count_jobs(&pool).await, 1, "the pending job itself fired");
    let fired = row(&pool, "lapse_hold", &hold).await.expect("the job");
    assert!(fired.fired_at().is_some());
    assert_eq!(effects(&pool).await.len(), 1);
}

#[tokio::test]
async fn a_job_that_already_fired_for_a_subject_does_not_fire_again() {
    let (_schema, pool) = schema_with_jobs().await;
    let app = commands(&pool, App::done());
    let first = app.jobs().fire("lapse_hold", Some("hold/1")).await;
    assert_eq!(first.expect("fired"), FireOutcome::Fired);

    let again = app
        .jobs()
        .fire("lapse_hold", Some("hold/1"))
        .await
        .expect("answered");

    assert_eq!(again, FireOutcome::AlreadyFired);
    assert_eq!(effects(&pool).await.len(), 1, "its effect committed once");
}

#[tokio::test]
async fn firing_one_job_by_hand_leaves_the_other_due_jobs_alone() {
    let (_schema, pool) = schema_with_jobs().await;
    let other = subject("hold/2");
    schedule(&pool, LapseHold, &other, -TimeDelta::seconds(1)).await;
    let app = commands(&pool, App::done());

    app.jobs()
        .fire("lapse_hold", Some("hold/1"))
        .await
        .expect("fired");

    let fired = effects(&pool).await;
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].subject, "hold/1");
    let waiting = row(&pool, "lapse_hold", &other).await.expect("the job");
    assert_eq!(waiting.fired_at(), None, "the other due job still waits");
    assert_eq!(waiting.attempts(), 0);
}

#[tokio::test]
async fn a_drain_hands_over_every_job_it_fires_to_fire_by_hand() {
    let (_schema, pool) = schema_with_jobs().await;
    let drain = JobsDrain::<Deadline, Recording>::new(pool.clone(), Recording::new(), quick())
        .expect("a drain of enum-based kinds")
        .serving_mounted(register_jobs(JobMounts::new(App::done())))
        .expect("the mounted jobs beside them");
    let jobs = drain.by_hand();

    assert_eq!(
        jobs.names(),
        [
            "hold.lapse",
            "bouwcheck.due",
            "reminder",
            "pin.auto-close",
            "lapse_hold",
            "invoice.reminder"
        ]
    );
    let outcome = jobs.fire("hold.lapse", Some("hold/1")).await;
    assert_eq!(outcome.expect("fired"), FireOutcome::Fired);
    let fired = effects(&pool).await;
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].kind, "hold.lapse");
}

#[tokio::test]
#[traced_test]
async fn a_firing_by_hand_is_logged_with_the_spans_and_events_of_the_surface() {
    let (_schema, pool) = schema_with_jobs().await;
    let app = commands(&pool, App::done());

    app.jobs()
        .fire("invoice.reminder", Some("invoice/1"))
        .await
        .expect("fired");

    assert!(logs_contain("jobs.fire_by_hand{name=\"invoice.reminder\""));
    assert!(logs_contain("jobs.fire{"));
    assert!(logs_contain("kind=invoice.reminder"));
    assert!(logs_contain("jobs.function{job=\"invoice.reminder\""));
    assert!(logs_contain("job function called job=\"invoice.reminder\""));
    assert!(logs_contain("job attempt answered outcome=\"fired\""));
}

#[tokio::test]
#[traced_test]
async fn a_job_failing_by_hand_is_logged_in_the_framework_once_by_the_drain_with_its_cause() {
    let (_schema, pool) = schema_with_jobs().await;
    let app = commands(&pool, App::refusing());

    let _failed = app
        .jobs()
        .fire("lapse_hold", Some("hold/1"))
        .await
        .expect_err("the job refused");

    logs_assert(|lines| {
        let logged: Vec<_> = lines
            .iter()
            .filter(|line| line.contains("TEST_JOB_001"))
            .collect();
        match logged.as_slice() {
            [once] if once.contains("outbox relay failed") && once.contains("cause: Refused") => {
                Ok(())
            }
            _ => Err(format!("{logged:#?}")),
        }
    });
}

/// A kind that repeats once a day, so only a run by hand makes it due in these tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
enum Daily {
    #[variant(value = "daily.tick")]
    Tick,
}

impl JobKind for Daily {
    fn every(&self) -> Option<Duration> {
        Some(Duration::from_secs(86_400))
    }
}

const TICK: Ticking = Ticking::Tick;

/// The same kind before it repeated: application code may still schedule it, which the repeating
/// kind refuses, so it puts a row there far ahead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
enum OnceTick {
    #[variant(value = "tick.two-seconds")]
    Tick,
}

impl JobKind for OnceTick {}

fn ticking(pool: &SqlPool, handler: std::sync::Arc<Recording>) -> JobsDrain<Ticking, Recording> {
    JobsDrain::new(pool.clone(), handler, quick()).expect("a drain")
}

async fn tick_row(pool: &SqlPool) -> ScheduledJob {
    support::job(pool, TICK, &subject(TICK.value()))
        .await
        .expect("the repeating job's row")
}

/// Asserts that the repeating row is pending, on the two-second grid after `before`.
fn assert_on_grid(row: &ScheduledJob, before: chrono::DateTime<chrono::Utc>) {
    assert_eq!(
        row.fired_at(),
        None,
        "a repeating job carries no fired mark"
    );
    assert_eq!(row.attempts(), 0);
    assert_eq!(row.last_error(), None);
    assert!(row.due_at() > before, "due after the run");
    assert_eq!(row.due_at().timestamp() % 2, 0, "on the grid");
    assert_eq!(row.due_at().timestamp_subsec_nanos(), 0);
}

#[tokio::test]
async fn a_repeating_job_is_fired_by_hand_with_no_subject_and_no_row() {
    let (_schema, pool) = schema_with_jobs().await;
    let jobs = ticking(&pool, Recording::new()).by_hand();
    let before = database_now(&pool).await;

    let outcome = jobs.fire("tick.two-seconds", None).await;

    assert_eq!(outcome.expect("fired"), FireOutcome::Repeated);
    assert_eq!(effects(&pool).await.len(), 1, "the effect committed");
    assert_on_grid(&tick_row(&pool).await, before);
    assert_eq!(count_jobs(&pool).await, 1);
}

#[tokio::test]
async fn a_repeating_job_pending_for_later_is_pulled_forward_and_left_on_its_grid() {
    let (_schema, pool) = schema_with_jobs().await;
    let later = database_now(&pool).await + TimeDelta::hours(1);
    let armed = schedule_at(&pool, OnceTick::Tick, &subject(TICK.value()), later)
        .await
        .expect("armed far ahead");
    assert_eq!(armed, Scheduled::Created);
    let jobs = ticking(&pool, Recording::new()).by_hand();
    let before = database_now(&pool).await;

    let outcome = jobs.fire("tick.two-seconds", None).await;

    assert_eq!(outcome.expect("fired"), FireOutcome::Repeated);
    assert_eq!(effects(&pool).await.len(), 1);
    let row = tick_row(&pool).await;
    assert_on_grid(&row, before);
    assert!(
        row.due_at() < later,
        "the schedule is the grid, not the old due time"
    );
}

#[tokio::test]
async fn a_subject_given_for_a_repeating_job_is_refused_before_any_write() {
    let (_schema, pool) = schema_with_jobs().await;
    let jobs = ticking(&pool, Recording::new()).by_hand();

    let refused = jobs
        .fire("tick.two-seconds", Some("anyone"))
        .await
        .expect_err("a repeating job has no subject");

    assert!(
        matches!(refused, JobError::RepeatingSubject { ref name } if name == "tick.two-seconds")
    );
    assert_eq!(refused.error_code(), "JOBS_026");
    assert_eq!(count_jobs(&pool).await, 0, "the table is unchanged");
    assert!(effects(&pool).await.is_empty());
}

#[tokio::test]
async fn a_one_shot_job_beside_a_repeating_one_still_needs_its_subject() {
    let (_schema, pool) = schema_with_jobs().await;
    let jobs = ticking(&pool, Recording::new()).by_hand();

    let refused = jobs.fire("hold.lapse", None).await.expect_err("no subject");

    assert_eq!(refused.error_code(), "JOBS_017");
    assert_eq!(count_jobs(&pool).await, 0);
}

#[tokio::test]
async fn a_repeating_job_failing_by_hand_stays_pending_with_its_code_recorded() {
    let (_schema, pool) = schema_with_jobs().await;
    let jobs = ticking(&pool, Recording::refusing(1)).by_hand();

    let failed = jobs
        .fire("tick.two-seconds", None)
        .await
        .expect_err("the job refused");

    assert_eq!(failed.error_code(), "JOBS_011");
    assert!(effects(&pool).await.is_empty());
    let row = tick_row(&pool).await;
    assert_eq!(row.fired_at(), None, "it stays pending");
    assert_eq!(row.attempts(), 1, "with the failure counted");
    let recorded = row.last_error().expect("and recorded");
    assert!(recorded.contains("TEST_JOB_001"), "{recorded}");
}

#[tokio::test]
async fn a_run_by_hand_while_a_drain_ticks_fires_the_occurrence_once() {
    let (_schema, pool) = schema_with_jobs().await;
    let drain = JobsDrain::<Daily, Recording>::new(pool.clone(), Recording::new(), quick())
        .expect("a drain");
    let jobs = drain.by_hand();
    drain.arm_repeating().await.expect("armed");

    let (ticked, by_hand) = tokio::join!(drain.drain(100), jobs.fire("daily.tick", None));

    ticked.expect("a drain tick");
    assert!(
        by_hand.is_ok() || matches!(by_hand, Err(JobError::NotClaimed { .. })),
        "{by_hand:?}"
    );
    assert_eq!(
        effects(&pool).await.len(),
        1,
        "one effect for the occurrence"
    );
    let row = support::job(&pool, Daily::Tick, &subject("daily.tick"))
        .await
        .expect("the row");
    assert_eq!(row.fired_at(), None);
    assert_eq!(row.due_at().timestamp() % 86_400, 0, "on the grid");
}
