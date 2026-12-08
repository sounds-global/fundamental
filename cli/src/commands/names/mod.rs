//! `fun names`: the stored names each app mounts, checked against its committed `names.lock`.

mod check;
mod names_args;
mod names_command;

pub(crate) use check::run;
pub(crate) use names_args::NamesArgs;

pub(super) use names_command::NamesCommand;
