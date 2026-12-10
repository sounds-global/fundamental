//! A handler that records each attempt as an [`Effect`] and answers the verdicts it was given.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::TimeDelta;
use fundamental_core::AnyError;
use fundamental_db::RepositoryTransaction;
use fundamental_jobs::{Fire, FiringJob, JobHandler, JobKind};
use fundamental_sql::SqlTransaction;
use tokio::time::sleep;
use uuid::Uuid;

use super::Effect;

/// One verdict a [`Scripted`] handler answers, decided from the job it is asked about.
#[derive(Clone, Copy, Debug)]
pub enum Step {
    /// Fired, and done.
    Done,
    /// Postponed this long after the database's clock in the fire transaction.
    PostponeBy(TimeDelta),
    /// Postponed this long after the job's due time — before the clock for a job already due.
    PostponeFromDue(TimeDelta),
    /// Deferred, to be tried again after the backoff.
    Defer,
    /// Deferred after holding the fire transaction this long — a handler slower than the cadence.
    DeferAfter(Duration),
}

/// Records every attempt as an [`Effect`], then answers the next scripted verdict; `Done` once the
/// script runs out.
pub struct Scripted {
    sequence: AtomicI64,
    steps: Mutex<VecDeque<Step>>,
}

impl Scripted {
    /// A handler that answers `steps` in order, one per attempt.
    pub fn new(steps: impl IntoIterator<Item = Step>) -> Arc<Self> {
        Arc::new(Self {
            sequence: AtomicI64::new(0),
            steps: Mutex::new(steps.into_iter().collect()),
        })
    }

    fn next_step(&self) -> Step {
        self.steps
            .lock()
            .map(|mut steps| steps.pop_front())
            .expect("the script lock")
            .unwrap_or(Step::Done)
    }
}

impl<K: JobKind> JobHandler<K> for Scripted {
    async fn fire(&self, tx: &mut SqlTransaction, job: &FiringJob<K>) -> Result<Fire, AnyError> {
        let effect = Effect {
            id: Uuid::new_v4(),
            kind: job.kind.value().to_owned(),
            subject: job.subject.as_str().to_owned(),
            due_at: job.due_at,
            fired_at: job.fired_at,
            sequence: self.sequence.fetch_add(1, Ordering::SeqCst),
        };
        RepositoryTransaction::insert(tx, &effect)
            .await
            .map_err(AnyError::new)?;
        Ok(match self.next_step() {
            Step::Done => Fire::Done,
            Step::PostponeBy(span) => Fire::NotBefore(job.fired_at + span),
            Step::PostponeFromDue(span) => Fire::NotBefore(job.due_at + span),
            Step::Defer => Fire::Defer,
            Step::DeferAfter(held) => {
                sleep(held).await;
                Fire::Defer
            }
        })
    }
}
