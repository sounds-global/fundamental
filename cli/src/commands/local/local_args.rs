//! [`LocalArgs`]: the arguments of `fun local`, one subcommand.

use clap::Args;

use super::LocalCommand;

#[derive(Debug, Args)]
pub(crate) struct LocalArgs {
    #[command(subcommand)]
    pub(crate) command: LocalCommand,
}

#[cfg(test)]
mod tests {
    use std::iter::once;

    use clap::Parser;
    use clap::error::ErrorKind;

    use super::*;
    use crate::commands::local::{EnvArgs, InstanceArgs, SetupArgs};

    #[derive(Debug, Parser)]
    struct Probe {
        #[command(flatten)]
        args: LocalArgs,
    }

    fn parse(words: &[&str]) -> LocalCommand {
        Probe::try_parse_from(once("local").chain(words.iter().copied()))
            .expect("parses")
            .args
            .command
    }

    #[test]
    fn setup_parses_with_its_print_flag() {
        assert!(matches!(
            parse(&["setup", "--print"]),
            LocalCommand::Setup(SetupArgs { print: true })
        ));
    }

    #[test]
    fn trust_parses_with_no_arguments() {
        assert!(matches!(parse(&["trust"]), LocalCommand::Trust));
    }

    #[test]
    fn up_parses_with_its_label() {
        assert!(matches!(
            parse(&["up", "--label", "ci"]),
            LocalCommand::Up(InstanceArgs { label: Some(ref label) }) if label == "ci"
        ));
    }

    #[test]
    fn status_parses_with_its_label() {
        assert!(matches!(
            parse(&["status", "--label", "ci"]),
            LocalCommand::Status(InstanceArgs { label: Some(ref label) }) if label == "ci"
        ));
    }

    #[test]
    fn env_parses_with_its_names_flag() {
        assert!(matches!(
            parse(&["env", "--names"]),
            LocalCommand::Env(EnvArgs { names: true, .. })
        ));
    }

    #[test]
    fn env_without_names_prints_the_whole_instance() {
        assert!(matches!(
            parse(&["env"]),
            LocalCommand::Env(EnvArgs { names: false, .. })
        ));
    }

    #[test]
    fn forget_parses_with_its_label() {
        assert!(matches!(
            parse(&["forget", "--label", "ci"]),
            LocalCommand::Forget(InstanceArgs { label: Some(ref label) }) if label == "ci"
        ));
    }

    #[test]
    fn an_unknown_verb_is_refused_as_an_invalid_subcommand() {
        let refused = Probe::try_parse_from(["local", "down"]).expect_err("down is no verb");
        assert_eq!(refused.kind(), ErrorKind::InvalidSubcommand);
    }
}
