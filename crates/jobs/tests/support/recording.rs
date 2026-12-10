//! A handler that records each fire as an [`Effect`], and can refuse or park on the way.

use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};

use fundamental_core::AnyError;
use fundamental_db::RepositoryTransaction;
use fundamental_jobs::{Fire, FiringJob, JobHandler, JobKind};
use fundamental_macros::Error;
use fundamental_sql::SqlTransaction;
use uuid::Uuid;

use super::{Effect, Parking};

/// What a [`Recording`] handler answers while it has refusals left.
#[derive(Debug, Error)]
pub enum HandlerRefused {
    #[error(
        code = "TEST_JOB_001",
        message = "the hold service refused",
        status = 503
    )]
    Refused,
}

/// Writes one [`Effect`] per fire; parks after writing it when told to, refuses while it has
/// refusals left.
pub struct Recording {
    sequence: AtomicI64,
    refusals: AtomicU32,
    park: Option<Arc<Parking>>,
}

impl Recording {
    /// A handler that writes every fire and never refuses or parks.
    pub fn new() -> Arc<Self> {
        with(0, None)
    }

    /// A handler that refuses its first `times` fires, then writes every fire.
    pub fn refusing(times: u32) -> Arc<Self> {
        with(times, None)
    }

    /// A handler that parks at `parking` after writing each fire, inside the fire transaction.
    pub fn parking(parking: Arc<Parking>) -> Arc<Self> {
        with(0, Some(parking))
    }
}

impl<K: JobKind> JobHandler<K> for Recording {
    async fn fire(&self, tx: &mut SqlTransaction, job: &FiringJob<K>) -> Result<Fire, AnyError> {
        if self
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
            sequence: self.sequence.fetch_add(1, Ordering::SeqCst),
        };
        RepositoryTransaction::insert(tx, &effect)
            .await
            .map_err(AnyError::new)?;
        if let Some(park) = &self.park {
            park.reached.notify_one();
            pending::<()>().await;
        }
        Ok(Fire::Done)
    }
}

fn with(refusals: u32, park: Option<Arc<Parking>>) -> Arc<Recording> {
    Arc::new(Recording {
        sequence: AtomicI64::new(0),
        refusals: AtomicU32::new(refusals),
        park,
    })
}
