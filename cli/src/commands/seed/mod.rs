//! `fun seed`: run a project's database seeds.

mod run;
mod seed_args;

pub(crate) use run::run;
pub(crate) use seed_args::SeedArgs;
