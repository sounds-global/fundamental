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
    use super::*;
    use crate::commands::local::{InstanceArgs, SetupArgs};
    use clap::Parser;

    #[derive(Parser)]
    struct Probe {
        #[command(flatten)]
        args: LocalArgs,
    }

    #[test]
    fn each_verb_parses_into_its_local_command() {
        let up = Probe::try_parse_from(["fun", "up", "--label", "ci"]).expect("up parses");
        assert!(matches!(
            up.args.command,
            LocalCommand::Up(InstanceArgs { label: Some(ref l) }) if l == "ci"
        ));
        let trust = Probe::try_parse_from(["fun", "trust"]).expect("trust parses");
        assert!(matches!(trust.args.command, LocalCommand::Trust));
        let setup = Probe::try_parse_from(["fun", "setup", "--print"]).expect("setup parses");
        assert!(matches!(
            setup.args.command,
            LocalCommand::Setup(SetupArgs { print: true })
        ));
    }

    #[test]
    fn an_unknown_verb_is_refused() {
        assert!(Probe::try_parse_from(["fun", "down"]).is_err());
    }
}
