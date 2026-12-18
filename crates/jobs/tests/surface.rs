//! A `JobsSurface` refuses a bad declaration before it starts, and once started fires what falls
//! due and stops cleanly. At start it says which pending jobs are stored under a kind it does not
//! serve, and starts anyway: another app may be the one serving that kind.

mod support;

use std::time::Duration;

use chrono::TimeDelta;
use fundamental_core::{AnyError, Error as _, Variant as _};
use fundamental_jobs::{
    Fire, FiringJob, JobContext, JobFunction, JobKind, JobMounts, JobsSettings, JobsSurface,
    ScheduledJob,
};
use fundamental_macros::Variant;
use fundamental_runtime::Surface;
use fundamental_sql::SqlPool;
use support::{
    Deadline, Effect, OldDeadline, Recording, Ticking, UNCOUNTED, count_jobs, database_now,
    effects, job, schedule, subject, unserved_errors,
};
use tracing_test::traced_test;

fn polling_often() -> JobsSettings {
    JobsSettings {
        poll_interval_ms: 100,
        ..support::quick()
    }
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

fn inventorying_soon() -> JobsSettings {
    JobsSettings {
        inventory_interval_secs: 5,
        ..polling_often()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
enum Instant {
    #[variant(value = "instant")]
    Tick,
}

impl JobKind for Instant {
    fn every(&self) -> Option<Duration> {
        Some(Duration::ZERO)
    }
}

fn ticking(pool: &SqlPool, settings: JobsSettings) -> Box<JobsSurface<Ticking, Recording>> {
    Box::new(
        JobsSurface::<Ticking, Recording>::new("jobs", pool.clone(), Recording::new(), settings)
            .expect("a surface"),
    )
}

/// A mounted job repeating every two seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
enum Sweep {
    #[variant(value = "mounted.sweep")]
    Sweep,
}

impl JobKind for Sweep {
    fn every(&self) -> Option<Duration> {
        Some(Duration::from_secs(2))
    }
}

impl JobFunction for Sweep {
    type State = ();

    const NAME: &'static str = "mounted.sweep";

    async fn fire(_ctx: JobContext<'_, ()>, _job: &FiringJob<Self>) -> Result<Fire, AnyError> {
        Ok(Fire::Done)
    }
}

async fn tick_row(pool: &SqlPool) -> Option<ScheduledJob> {
    job(pool, Ticking::Tick, &subject(Ticking::Tick.value())).await
}

/// Waits until `done` holds of the tick's row, for at most `secs` seconds.
async fn until_row(
    pool: &SqlPool,
    secs: u64,
    done: impl Fn(Option<&ScheduledJob>) -> bool,
) -> bool {
    for _ in 0..secs * 10 {
        if done(tick_row(pool).await.as_ref()) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

#[tokio::test]
async fn a_started_surface_arms_a_repeating_kind_before_its_first_claim_and_fires_it() {
    let (_schema, pool) = support::schema_with_jobs().await;

    let guard = ticking(&pool, polling_often())
        .start()
        .await
        .expect("started");

    let armed = tick_row(&pool).await.expect("armed by the time it started");
    assert_eq!(armed.fired_at(), None);
    assert!(
        effects(&pool).await.is_empty(),
        "nothing fired before the arming"
    );
    let fired = fired(&pool).await;
    guard.stop().await.expect("a clean stop");
    assert_eq!(
        fired.len(),
        1,
        "the occurrence fired once, with no scheduling call"
    );
    assert_eq!(fired[0].kind, "tick.two-seconds");
}

#[tokio::test]
async fn a_mounted_surface_arms_a_repeating_job_when_it_starts() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let surface = JobsSurface::mounting(
        "jobs",
        pool.clone(),
        JobMounts::new(()).mount::<Sweep>(),
        polling_often(),
    )
    .expect("a mounted surface");

    let guard = Box::new(surface).start().await.expect("started");
    let armed = job(&pool, Sweep::Sweep, &subject(Sweep::Sweep.value())).await;
    guard.stop().await.expect("a clean stop");

    assert!(armed.is_some(), "armed by the time it started");
}

#[traced_test]
#[tokio::test]
async fn a_running_surface_creates_a_removed_row_and_pulls_back_a_late_one() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let guard = ticking(&pool, inventorying_soon())
        .start()
        .await
        .expect("started");

    pool.execute("DELETE FROM fundamental_jobs")
        .await
        .expect("removed by hand");
    let created = until_row(&pool, 15, |row| row.is_some()).await;

    let later = database_now(&pool).await + TimeDelta::hours(1);
    pool.execute(
        "UPDATE fundamental_jobs SET due_at = now() + INTERVAL '2 hours', \
         next_attempt_at = now() + INTERVAL '2 hours'",
    )
    .await
    .expect("moved by hand");
    let pulled = until_row(&pool, 15, |row| row.is_some_and(|row| row.due_at() < later)).await;
    guard.stop().await.expect("a clean stop");

    assert!(
        created,
        "the row is created again within an inventory interval"
    );
    assert!(
        pulled,
        "the late row is pulled back within an inventory interval"
    );
}

#[tokio::test]
async fn two_surfaces_starting_together_leave_one_row_and_fire_each_occurrence_once() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let first = ticking(&pool, polling_often());
    let second = ticking(&pool, polling_often());

    let (first, second) = tokio::join!(first.start(), second.start());
    let (first, second) = (first.expect("started"), second.expect("started"));
    let mut fired = Vec::new();
    for _ in 0..100 {
        fired = effects(&pool).await;
        if fired.len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    first.stop().await.expect("a clean stop");
    second.stop().await.expect("a clean stop");

    assert_eq!(count_jobs(&pool).await, 1);
    assert!(fired.len() >= 2, "two occurrences fired");
    let mut due: Vec<_> = fired.iter().map(|effect| effect.due_at).collect();
    due.sort();
    due.dedup();
    assert_eq!(due.len(), fired.len(), "no occurrence fired twice");
}

#[tokio::test]
async fn a_surface_refuses_a_kind_with_an_out_of_bounds_interval() {
    let (_schema, pool) = support::schema_with_jobs().await;

    let refused = JobsSurface::<Instant, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        JobsSettings::default(),
    )
    .err()
    .expect("refused");

    assert_eq!(refused.error_code(), "JOBS_002");
    assert_eq!(count_jobs(&pool).await, 0);
}

#[tokio::test]
async fn a_surface_leaves_the_repeating_row_of_a_kind_it_does_not_serve_alone() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let guard = ticking(&pool, polling_often())
        .start()
        .await
        .expect("started");
    guard.stop().await.expect("a clean stop");
    pool.execute(
        "UPDATE fundamental_jobs SET due_at = now() + INTERVAL '2 hours', \
         next_attempt_at = now() + INTERVAL '2 hours'",
    )
    .await
    .expect("moved by hand");
    let before = tick_row(&pool).await.expect("stored");
    let surface = JobsSurface::<Deadline, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        inventorying_soon(),
    )
    .expect("a surface serving only deadlines");

    let guard = Box::new(surface).start().await.expect("started");
    tokio::time::sleep(Duration::from_secs(6)).await;
    guard.stop().await.expect("a clean stop");

    assert_eq!(tick_row(&pool).await, Some(before));
    assert_eq!(count_jobs(&pool).await, 1);
}

#[tokio::test]
async fn a_started_surface_fires_what_falls_due_and_stops() {
    let (_schema, pool) = support::schema_with_jobs().await;
    let surface = JobsSurface::<Deadline, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        polling_often(),
    )
    .expect("a surface");
    let guard = Box::new(surface).start().await.expect("started");

    let hold = subject("hold/1");
    schedule(
        &pool,
        Deadline::HoldLapse,
        &hold,
        TimeDelta::milliseconds(300),
    )
    .await;

    let fired = fired(&pool).await;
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
    guard.stop().await.expect("a clean stop");

    logs_assert(unserved_errors(1));
    assert!(logs_contain(
        "counts={\"bouwcheck.due\": 2, \"pin.auto-close\": 1}"
    ));
    assert!(logs_contain("jobs.unserved_kinds{surface=\"jobs\"}"));
}

#[tokio::test]
async fn a_surface_beside_pending_jobs_of_kinds_it_does_not_serve_fires_the_kind_it_serves() {
    let (_schema, pool) = support::schema_with_jobs().await;
    schedule(
        &pool,
        Deadline::BouwcheckDue,
        &subject("site/1"),
        -TimeDelta::seconds(1),
    )
    .await;
    let surface = JobsSurface::<OldDeadline, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        polling_often(),
    )
    .expect("a surface serving only hold.lapse");
    let guard = Box::new(surface).start().await.expect("started");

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
async fn a_surface_that_cannot_count_the_pending_jobs_logs_a_warning_and_starts() {
    let (_schema, pool) = support::schema_without_jobs().await;
    let surface = JobsSurface::<Deadline, Recording>::new(
        "jobs",
        pool.clone(),
        Recording::new(),
        polling_often(),
    )
    .expect("a surface");

    let guard = Box::new(surface)
        .start()
        .await
        .expect("started all the same");
    guard.stop().await.expect("a clean stop");

    logs_assert(|lines: &[&str]| {
        let warnings = lines
            .iter()
            .filter(|line| {
                line.contains("WARN")
                    && line.contains(UNCOUNTED)
                    && line.contains("jobs.unserved_kinds{surface=\"jobs\"}")
                    && line.contains("code=")
            })
            .count();
        if warnings == 1 {
            Ok(())
        } else {
            Err(format!(
                "{warnings} warnings that the count failed, not one"
            ))
        }
    });
    logs_assert(unserved_errors(0));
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
