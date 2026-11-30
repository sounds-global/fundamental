//! `fun add`: extend a project `fun new` created, located from the nearest `fun.toml`.

mod add_app_args;
mod add_args;
mod add_authz_args;
mod add_command;
mod add_command_args;
mod add_commands_args;
mod add_domain_args;
mod add_migrations_args;
mod add_seeds_args;
mod add_surface_args;
mod app;
mod app_lib;
mod authz;
mod authz_module_source;
mod command;
mod commands;
mod domain;
mod migrations;
mod run;
mod seeds;
mod surface;
mod surface_addition;

pub(crate) use add_args::AddArgs;
pub(crate) use run::run;

pub(super) use add_app_args::AddAppArgs;
pub(super) use add_authz_args::AddAuthzArgs;
pub(super) use add_command::AddCommand;
pub(super) use add_command_args::AddCommandArgs;
pub(super) use add_commands_args::AddCommandsArgs;
pub(super) use add_domain_args::AddDomainArgs;
pub(super) use add_migrations_args::AddMigrationsArgs;
pub(super) use add_seeds_args::AddSeedsArgs;
pub(super) use add_surface_args::AddSurfaceArgs;
pub(super) use surface_addition::SurfaceAddition;
