use chrono::{DateTime, Utc};
use std::future::Future;
use std::time::Duration;

/// The time as a [`MeilisearchIndex`](crate::MeilisearchIndex) sees it; a test hands it a clock
/// of its own, so nothing waits.
pub trait MeilisearchClock: Send + Sync + 'static {
    /// The date and time now, which the end of a tenant key is counted from.
    fn now(&self) -> DateTime<Utc>;

    /// Waits for `pause`, before the index asks again whether a write is done.
    fn sleep(&self, pause: Duration) -> impl Future<Output = ()> + Send;
}

/// The system's clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl MeilisearchClock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }

    async fn sleep(&self, pause: Duration) {
        tokio::time::sleep(pause).await;
    }
}
