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
pub(crate) use timestamp::migration_timestamp;

use migrate_command::MigrateCommand;
use migrate_create_args::MigrateCreateArgs;
use migrate_generate_args::MigrateGenerateArgs;
use migrate_list_args::MigrateListArgs;
use migrate_rebase_args::MigrateRebaseArgs;
use migrate_regenerate_args::MigrateRegenerateArgs;
use migrate_resolve_args::MigrateResolveArgs;
use migrate_run_args::MigrateRunArgs;
use migrate_verify_args::MigrateVerifyArgs;
