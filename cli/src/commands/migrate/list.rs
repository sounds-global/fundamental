//! `fun migrate list`: list the migrations discovered for an app.

use fundamental::build::discover_migrations;
use tracing::instrument;

use super::MigrateListArgs;
use crate::helpers::Project;
use crate::{CliResult, CommandContext};

/// Print every migration for the app: its engine, name, and whether a down script exists.
///
/// # Errors
/// A [`CliError`](crate::CliError) if the project cannot be found, and
/// [`CliError::Build`](crate::CliError::Build) forwarding the
/// `BUILD_0xx` code, with its cause, when the migrations tree cannot be read.
#[instrument(skip_all, fields(app = %args.app), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn run(args: MigrateListArgs, ctx: CommandContext) -> CliResult<()> {
    let project = Project::discover()?;
    let app_dir = project.app_dir(&args.app);

    let migrations = discover_migrations(&app_dir)?;

    let ui = ctx.ui();
    if migrations.is_empty() {
        ui.status(format!("no migrations found for app {}", args.app));
        return Ok(());
    }

    let rows: Vec<Vec<String>> = migrations
        .iter()
        .map(|m| {
            let down = if m.down.is_some() {
                ui.ok("yes")
            } else {
                ui.warn("no")
            };
            vec![m.engine.clone(), m.name.clone(), down]
        })
        .collect();

    ui.blank();
    ui.table(&["ENGINE", "NAME", "DOWN"], &rows);
    ui.blank();
    Ok(())
}
