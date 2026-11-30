//! [`AddCommand`]: the subcommands of `fun add`, one variant per verb.
//!
//! It is the enum of every `fun add` verb, not the `fun add command` verb: the arguments of
//! `fun add command` and `fun add commands` are [`AddCommandArgs`] and [`AddCommandsArgs`].

use clap::Subcommand;

use super::{
    AddAppArgs, AddAuthzArgs, AddCommandArgs, AddCommandsArgs, AddDomainArgs, AddMigrationsArgs,
    AddSeedsArgs, AddSurfaceArgs,
};

/// The enum of every `fun add` verb, not the `fun add command` verb.
///
/// The arguments of `fun add command` and `fun add commands` are [`AddCommandArgs`] and
/// [`AddCommandsArgs`].
#[derive(Debug, Subcommand)]
pub(crate) enum AddCommand {
    /// Add a new app crate and register it in `fun.toml`.
    App(AddAppArgs),
    /// Add a domain crate at `domain/<name>/` and register it in the workspace.
    Domain(AddDomainArgs),
    /// Add a runtime surface to an existing app.
    Surface(AddSurfaceArgs),
    /// Create a `migrations/<engine>/` directory with a sample first migration.
    Migrations(AddMigrationsArgs),
    /// Create a `seeds/` directory with a sample `#[seed]` stub.
    Seeds(AddSeedsArgs),
    /// Scaffold a Rust `commands` binary with a sample `#[command]` for `fun run`.
    Commands(AddCommandsArgs),
    /// Add a `[commands]` shell script to `fun.toml` for `fun run`.
    Command(AddCommandArgs),
    /// Wire authorization into an app: the engine and the schema assembled from its domains'
    /// namespaces.
    Authz(AddAuthzArgs),
}
