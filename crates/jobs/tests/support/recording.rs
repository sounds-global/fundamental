//! A handler that records each fire as an [`Effect`], and can refuse or park on the way.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};

use fundamental_core::AnyError;
use fundamental_db::RepositoryTransaction;
use fundamental_jobs::{Fire, FiringJob, JobHandler, JobKind};
use fundamental_macros::Error;
use fundamental_sql::SqlTransaction;
use tokio::sync::Notify;
use uuid::Uuid;

use super::Effect;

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

/// Where a parked handler says it has written its effect, and waits forever.
pub struct Parking {
    pub reached: Notify,
}

impl Recording {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            sequence: AtomicI64::new(0),
            refusals: AtomicU32::new(0),
            park: None,
        })
    }

    pub fn refusing(times: u32) -> Arc<Self> {
        Arc::new(Self {
            sequence: AtomicI64::new(0),
            refusals: AtomicU32::new(times),
            park: None,
        })
    }

    pub fn parking(parking: Arc<Parking>) -> Arc<Self> {
        Arc::new(Self {
            sequence: AtomicI64::new(0),
            refusals: AtomicU32::new(0),
            park: Some(parking),
        })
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
            std::future::pending::<()>().await;
        }
        Ok(Fire::Done)
    }
}
