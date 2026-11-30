//! [`MigrateArgs`]: the arguments of `fun migrate`, one subcommand.

use clap::Args;

use super::MigrateCommand;

#[derive(Debug, Args)]
pub(crate) struct MigrateArgs {
    #[command(subcommand)]
    pub command: MigrateCommand,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Probe {
        #[command(flatten)]
        args: MigrateArgs,
    }

    #[test]
    fn each_subcommand_name_reaches_its_own_arguments() {
        let parse = |argv: &[&str]| Probe::try_parse_from(argv).expect("parses").args.command;
        assert!(matches!(
            parse(&["fun", "verify"]),
            MigrateCommand::Verify(_)
        ));
        assert!(matches!(
            parse(&["fun", "resolve", "a", "--retry", "--reason", "why"]),
            MigrateCommand::Resolve(_)
        ));
        assert!(matches!(
            parse(&["fun", "rebase"]),
            MigrateCommand::Rebase(_)
        ));
        assert!(matches!(
            parse(&["fun", "regenerate"]),
            MigrateCommand::Regenerate(_)
        ));
    }

    #[test]
    fn an_unknown_subcommand_is_refused() {
        assert!(Probe::try_parse_from(["fun", "rewind"]).is_err());
    }
}
