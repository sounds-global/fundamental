//! Deadlines of four kinds, and handlers that record each fire as a row in the fire transaction.

// Each suite compiles this module into its own binary and uses a different part of it, so the
// rest is dead code there and its re-exports go unused.
#![allow(dead_code, unused_imports)]
#![expect(
    clippy::allow_attributes_without_reason,
    reason = "readability baseline"
)]

mod deadlines;
mod drain;
mod effects;
mod recording;
mod scheduling;
mod schema;
mod scripted;
mod start_up_log;
mod stored_jobs;

pub use deadlines::{Deadline, OldDeadline};
pub use drain::{drain, drain_until_idle, quick};
pub use effects::{Effect, effects, effects_for};
pub use recording::{HandlerRefused, Parking, Recording};
pub use scheduling::{database_now, schedule, schedule_at, schedule_created_at, subject};
pub use schema::{schema_with_jobs, schema_without_jobs, sealing};
pub use scripted::{Scripted, Step};
pub use start_up_log::{UNCOUNTED, UNSERVED, unserved_errors};
pub use stored_jobs::{count_jobs, job};
