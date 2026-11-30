//! [`MigrateCommand`]: the subcommands of `fun migrate`.

use clap::Subcommand;

use super::{
    MigrateCreateArgs, MigrateGenerateArgs, MigrateListArgs, MigrateRebaseArgs,
    MigrateRegenerateArgs, MigrateResolveArgs, MigrateRunArgs, MigrateVerifyArgs,
};

#[derive(Debug, Subcommand)]
pub(crate) enum MigrateCommand {
    /// Create a new timestamped migration pair (up + down).
    Create(MigrateCreateArgs),
    /// List the migrations discovered for an app.
    List(MigrateListArgs),
    /// Refuse if a migration on disk is unapplied, and report advisory schema drift.
    Check(MigrateRunArgs),
    /// Apply pending migrations to the live database.
    Apply(MigrateRunArgs),
    /// Show where each migration stands: applied, failed at a step, pending, or waiting
    Status(MigrateRunArgs),
    /// Settle a failed migration with a reason: retry its remaining steps, or record it applied
    Resolve(MigrateResolveArgs),
    /// Replay every migration from scratch and as the upgrade from the base, refusing any drift
    Verify(MigrateVerifyArgs),
    /// Write the next migration of every owner whose models need one (`baseline`: the first snapshot)
    Generate(MigrateGenerateArgs),
    /// Rewrite every owner's migration files as the generator writes them now, for undeployed files
    Regenerate(MigrateRegenerateArgs),
    /// Write this branch's migrations again on top of main's, as `git rebase` replays commits
    Rebase(MigrateRebaseArgs),
}
