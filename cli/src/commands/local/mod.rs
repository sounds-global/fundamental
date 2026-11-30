//! `fun local`: every project develops at its real names, on `.test`, over HTTPS.

mod env_args;
mod instance_args;
mod local_args;
mod local_verb;
mod run;
mod setup_args;

pub(crate) use local_args::LocalArgs;
pub(crate) use run::run;

use env_args::EnvArgs;
use instance_args::InstanceArgs;
use local_verb::LocalVerb;
use setup_args::SetupArgs;
