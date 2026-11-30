//! `fun authz`: work with the native authorization engine.

mod authz_args;
mod authz_command;
mod check;
mod client;
mod delete;
mod expand;
mod list_objects;
mod refs;
mod run;
mod schema_validate;
mod service_error;
mod write;

pub(crate) use authz_args::AuthzArgs;
pub(crate) use run::run;
pub(crate) use schema_validate::SchemaValidateArgs;

use authz_command::AuthzCommand;
use client::DEFAULT_NATS_URL;
use service_error::service_error;
