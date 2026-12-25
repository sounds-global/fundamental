//! What a table's encrypted columns hold and are sealed to, recorded by the migrator for a
//! store whose catalog cannot say it, and the rules a change to it is held to.

mod record;
mod seal_guard;
mod seal_refusal;
mod seal_step;
pub(crate) mod wording;

pub use record::SealRecord;
pub use seal_guard::SealGuard;
pub use seal_refusal::SealRefusal;
pub use seal_step::SealStep;
