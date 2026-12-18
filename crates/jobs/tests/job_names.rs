//! A `#[job]` function's marker is a one-kind job kind named after the function, unless the
//! attribute names it.

use std::time::Duration;

use fundamental_core::{AnyError, Variant};
use fundamental_db::IsolationLevel;
use fundamental_jobs::{Fire, FiringJob, JobContext, JobFunction, JobId, JobKind, JobSubject};
use fundamental_macros::job;

struct App;

#[job]
async fn lapse_hold(
    _ctx: JobContext<'_, App>,
    _job: &FiringJob<LapseHold>,
) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

#[job(name = "invoice.reminder", isolation = Serializable)]
async fn remind(_ctx: JobContext<'_, App>, _job: &FiringJob<Remind>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

#[job(every = "30s")]
async fn half_minute(
    _ctx: JobContext<'_, App>,
    _job: &FiringJob<HalfMinute>,
) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

#[job(every = "1m")]
async fn minute(_ctx: JobContext<'_, App>, _job: &FiringJob<Minute>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

#[job(every = "15m")]
async fn quarter_hour(
    _ctx: JobContext<'_, App>,
    _job: &FiringJob<QuarterHour>,
) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

#[job(every = "1h")]
async fn hour(_ctx: JobContext<'_, App>, _job: &FiringJob<Hour>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

#[job(every = "1d")]
async fn day(_ctx: JobContext<'_, App>, _job: &FiringJob<Day>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

#[job(every = "1m", isolation = Serializable, name = "invoice.tick")]
async fn both(_ctx: JobContext<'_, App>, _job: &FiringJob<Both>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

#[job(name = "minute.tick", every = "1m")]
async fn named_first(
    _ctx: JobContext<'_, App>,
    _job: &FiringJob<NamedFirst>,
) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

#[test]
fn a_job_without_every_does_not_repeat() {
    assert_eq!(LapseHold.every(), None);
    assert_eq!(Remind.every(), None);
}

#[test]
fn every_makes_the_marker_repeat_at_that_interval() {
    assert_eq!(HalfMinute.every(), Some(Duration::from_secs(30)));
    assert_eq!(Minute.every(), Some(Duration::from_secs(60)));
    assert_eq!(QuarterHour.every(), Some(Duration::from_secs(15 * 60)));
    assert_eq!(Hour.every(), Some(Duration::from_secs(3_600)));
    assert_eq!(Day.every(), Some(Duration::from_secs(86_400)));
}

#[test]
fn every_keeps_the_name_and_the_isolation_given_beside_it() {
    assert_eq!(Both.every(), Some(Duration::from_secs(60)));
    assert_eq!(<Both as JobFunction>::NAME, "invoice.tick");
    assert_eq!(
        <Both as JobFunction>::ISOLATION,
        IsolationLevel::Serializable
    );
    assert_eq!(NamedFirst.every(), Some(Duration::from_secs(60)));
    assert_eq!(NamedFirst.value(), "minute.tick");
    assert_eq!(
        <NamedFirst as JobFunction>::ISOLATION,
        IsolationLevel::RepeatableRead
    );
}

#[test]
fn a_job_is_named_after_its_function() {
    assert_eq!(<LapseHold as JobFunction>::NAME, "lapse_hold");
    assert_eq!(LapseHold.value(), "lapse_hold");
    assert_eq!(LapseHold::OPTIONS, [LapseHold]);
    assert_eq!(LapseHold::from_value("lapse_hold"), Some(LapseHold));
    assert_eq!(LapseHold::from_value("remind"), None);
}

#[test]
fn a_given_name_replaces_the_inferred_one() {
    assert_eq!(<Remind as JobFunction>::NAME, "invoice.reminder");
    assert_eq!(Remind.value(), "invoice.reminder");
    assert_eq!(Remind::from_value("invoice.reminder"), Some(Remind));
    assert_eq!(Remind::from_value("remind"), None);
}

#[test]
fn a_pinned_name_identifies_the_same_jobs_whatever_the_function_is_called() {
    let subject = JobSubject::new("invoice/1").expect("a subject");
    assert_ne!(JobId::of(Remind, &subject), JobId::of(LapseHold, &subject));
}

#[test]
fn the_isolation_is_the_handlers_default_unless_the_attribute_names_one() {
    assert_eq!(
        <LapseHold as JobFunction>::ISOLATION,
        IsolationLevel::RepeatableRead
    );
    assert_eq!(
        <Remind as JobFunction>::ISOLATION,
        IsolationLevel::Serializable
    );
}
