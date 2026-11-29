//! `fun add`: extend a project `fun new` created, located from the nearest `fun.toml`.

mod app;
mod app_lib;
mod authz;
mod command;
mod commands;
mod domain;
mod domain_feature;
mod input;
mod migrations;
mod run;
mod seeds;
mod surface;
mod surface_addition;

pub(crate) use app_lib::ask_domain_feature;
pub(crate) use domain_feature::DomainFeature;
pub(crate) use input::AddArgs;
pub(crate) use run::run;

use surface_addition::SurfaceAddition;

use input::{
    AddAppArgs, AddAuthzArgs, AddCommand, AddCommandArgs, AddCommandsArgs, AddDomainArgs,
    AddMigrationsArgs, AddSeedsArgs, AddSurfaceArgs,
};
