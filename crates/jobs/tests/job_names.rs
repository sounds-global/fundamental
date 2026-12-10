//! A `#[job]` function's marker is a one-kind job kind named after the function, unless the
//! attribute names it.

use fundamental_core::{AnyError, Variant};
use fundamental_db::IsolationLevel;
use fundamental_jobs::{Fire, FiringJob, JobContext, JobFunction, JobId, JobSubject};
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
