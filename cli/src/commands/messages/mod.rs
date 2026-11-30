//! `fun messages`: a project's MessageFormat 2 messages, checked per language.

mod check;
mod messages_args;
mod messages_command;

pub(crate) use check::run;
pub(crate) use messages_args::MessagesArgs;

pub(super) use messages_command::MessagesCommand;
