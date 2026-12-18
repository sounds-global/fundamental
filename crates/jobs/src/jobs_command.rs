//! [`jobs_command`]: `fun run jobs:<name>`, firing one mounted job once by hand.

use std::io::{Write as _, stdout};

use fundamental_command::{Command, CommandArgs, CommandError};
use fundamental_core::AnyError;
use tracing::instrument;

use crate::JobsContext;

/// The `jobs:<name>` commands: `fun run jobs:<name> --subject <id>` fires the mounted job
/// `<name>` about the record `<id>` once, in the command's own process, and prints what the
/// attempt found. A repeating job takes no `--subject`: `fun run jobs:<name>`.
///
/// One command serves every mounted job, so an application writes no command per job. It lists
/// this one entry in `commands_main!`, over a context that implements [`JobsContext`]:
///
/// ```no_run
/// use fundamental_jobs::{JobsContext, ManualJobs};
/// use fundamental_macros::commands_main;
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
///
/// # async fn connect() -> Commands { unimplemented!() }
/// commands_main! {
///     context = connect().await,
///     commands = [fundamental_jobs::jobs],
/// }
/// ```
///
/// Through the umbrella crate the entry is `fundamental::jobs::jobs`. `fun run --list` shows
/// it as `jobs:<name>`, and `fun run --list --verify` expects the binary to register `jobs:*`.
///
/// A name that is not mounted is refused with the mounted names, a missing `--subject` is
/// refused for a one-shot job, and a job that fails exits non-zero with its error code. A
/// repeating job is fired with no `--subject` (one is refused); it prints `repeated` and stays on
/// its grid. See
/// [`ManualJobs::fire`](crate::ManualJobs::fire).
pub fn jobs_command<C: JobsContext + Sync>() -> Command<C> {
    Command::for_namespace(
        "jobs",
        Some(
            "Fire a mounted job once: `fun run jobs:<name> --subject <id>` (a repeating job takes no \
             `--subject`)",
        ),
        |ctx, name, args| Box::pin(fire(ctx, name, args)),
    )
}

#[instrument(name = "jobs.command", skip(ctx, args), fields(job = %name))]
async fn fire<C: JobsContext + Sync>(
    ctx: &C,
    name: String,
    args: CommandArgs,
) -> Result<(), CommandError> {
    let subject = args.flag_value("--subject");
    let outcome = ctx
        .jobs()
        .fire(&name, subject)
        .await
        .map_err(|error| CommandError::Other(AnyError::new(error)))?;
    let subject = subject.map(|id| format!(" {id}")).unwrap_or_default();
    writeln!(stdout().lock(), "{name}{subject}: {}", outcome.as_str())
        .map_err(|error| CommandError::msg(format!("writing: {error}")))
}
