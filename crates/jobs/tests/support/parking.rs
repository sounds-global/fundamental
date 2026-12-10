//! Where a parked [`Recording`](super::Recording) handler says it has written its effect.

use tokio::sync::Notify;

/// Where a parked handler says it has written its effect, and waits forever.
pub struct Parking {
    /// Notified once a parked handler has written its effect and stopped inside the transaction.
    pub reached: Notify,
}
