//! Deadlines of four kinds, and handlers that record each fire as a row in the fire transaction.

// Each suite compiles this module into its own binary and uses a different part of it, so the
// rest is dead code there and its re-exports go unused. Unused imports are warned of again inside
// each child module, so the allowance covers only the re-exports below.
#![allow(dead_code, unused_imports)]
#![expect(
    clippy::allow_attributes_without_reason,
    reason = "readability baseline"
)]

#[warn(unused_imports)]
mod deadlines;
#[warn(unused_imports)]
mod drain;
#[warn(unused_imports)]
mod effects;
#[warn(unused_imports)]
mod leasing;
#[warn(unused_imports)]
mod parking;
#[warn(unused_imports)]
mod recording;
#[warn(unused_imports)]
mod scheduling;
#[warn(unused_imports)]
mod schema;
#[warn(unused_imports)]
mod scripted;
#[warn(unused_imports)]
mod sealing;
#[warn(unused_imports)]
mod start_up_log;
#[warn(unused_imports)]
mod stored_jobs;

pub use deadlines::{Deadline, OldDeadline, Ticking};
pub use drain::{drain, drain_until_idle, quick};
pub use effects::{Effect, effects, effects_for};
pub use leasing::{claim, past_the_lease};
pub use parking::Parking;
pub use recording::{HandlerRefused, Recording};
pub use scheduling::{database_now, schedule, schedule_at, schedule_created_at, subject};
pub use schema::{schema_with_jobs, schema_without_jobs};
pub use scripted::{Scripted, Step};
pub use sealing::sealing;
pub use start_up_log::{UNCOUNTED, UNSERVED, unserved_errors};
pub use stored_jobs::{count_jobs, job};
