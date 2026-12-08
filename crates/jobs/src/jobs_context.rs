//! [`JobsContext`]: how the `jobs:` command finds an app's jobs.

use crate::ManualJobs;

/// An app context that holds the jobs it can fire by hand, so `fun run jobs:<name>` can run
/// against it.
///
/// ```no_run
/// use fundamental_jobs::{JobsContext, ManualJobs};
///
/// struct Commands {
///     jobs: ManualJobs,
/// }
///
/// impl JobsContext for Commands {
///     fn jobs(&self) -> &ManualJobs {
///         &self.jobs
///     }
/// }
/// ```
pub trait JobsContext {
    /// The jobs the app can fire by hand.
    fn jobs(&self) -> &ManualJobs;
}
