//! `fun migrate`: manage an app's database migrations.

mod create;
mod generate;
mod list;
mod migrate_args;
mod migrate_command;
mod migrate_create_args;
mod migrate_generate_args;
mod migrate_list_args;
mod migrate_rebase_args;
mod migrate_regenerate_args;
mod migrate_resolve_args;
mod migrate_run_args;
mod migrate_verify_args;
mod rebase;
mod resolve;
mod revision;
mod run;
mod spawn;
mod timestamp;
mod verify;

pub(crate) use migrate_args::MigrateArgs;
pub(crate) use run::run;
pub(crate) use spawn::spawn as spawn_migrate_binary;
pub(crate) use timestamp::migration_timestamp;

pub(super) use migrate_command::MigrateCommand;
pub(super) use migrate_create_args::MigrateCreateArgs;
pub(super) use migrate_generate_args::MigrateGenerateArgs;
pub(super) use migrate_list_args::MigrateListArgs;
pub(super) use migrate_rebase_args::MigrateRebaseArgs;
pub(super) use migrate_regenerate_args::MigrateRegenerateArgs;
pub(super) use migrate_resolve_args::MigrateResolveArgs;
pub(super) use migrate_run_args::MigrateRunArgs;
pub(super) use migrate_verify_args::MigrateVerifyArgs;
