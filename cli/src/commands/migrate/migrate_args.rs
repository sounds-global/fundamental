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
    use crate::commands::migrate::{
        MigrateRebaseArgs, MigrateRegenerateArgs, MigrateResolveArgs, MigrateVerifyArgs,
    };
    use clap::Parser;

    #[derive(Parser)]
    struct Probe {
        #[command(flatten)]
        args: MigrateArgs,
    }

    #[test]
    fn verify_parses_with_an_app_and_a_base_or_neither() {
        let probe = Probe::try_parse_from(["fun", "verify", "--app", "ops", "--base", "3953fc6"])
            .expect("verify parses");
        assert!(matches!(
            probe.args.command,
            MigrateCommand::Verify(MigrateVerifyArgs { app: Some(ref a), base: Some(ref b) })
                if a == "ops" && b == "3953fc6"
        ));
        let every = Probe::try_parse_from(["fun", "verify"]).expect("every app");
        assert!(matches!(
            every.args.command,
            MigrateCommand::Verify(MigrateVerifyArgs {
                app: None,
                base: None
            })
        ));
    }

    #[test]
    fn resolve_takes_one_act_and_a_reason() {
        let probe = Probe::try_parse_from([
            "fun",
            "resolve",
            "0007_index_orders",
            "--retry",
            "--reason",
            "timeout at peak",
            "--app",
            "ops",
        ])
        .expect("resolve parses");
        assert!(matches!(
            probe.args.command,
            MigrateCommand::Resolve(MigrateResolveArgs { ref name, retry: true, applied: false, ref reason, app: Some(ref app), .. })
                if name == "0007_index_orders" && reason == "timeout at peak" && app == "ops"
        ));
    }

    #[test]
    fn resolve_without_exactly_one_act_and_a_reason_is_refused() {
        for refused in [
            &["fun", "resolve", "a", "--reason", "why"][..],
            &[
                "fun",
                "resolve",
                "a",
                "--retry",
                "--applied",
                "--reason",
                "why",
            ],
            &["fun", "resolve", "a", "--retry"],
            &["fun", "resolve", "a", "--rolled-back", "--reason", "why"],
            &["fun", "resolve", "--retry", "--reason", "why"],
        ] {
            assert!(Probe::try_parse_from(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn rebase_parses_with_an_upstream_and_an_owner_or_neither() {
        let probe = Probe::try_parse_from(["fun", "rebase", "-p", "newsroom"]).expect("rebase");
        assert!(matches!(
            probe.args.command,
            MigrateCommand::Rebase(MigrateRebaseArgs { upstream: None, package: Some(ref p) })
                if p == "newsroom"
        ));
        let named = Probe::try_parse_from(["fun", "rebase", "release/1.2"]).expect("an upstream");
        assert!(matches!(
            named.args.command,
            MigrateCommand::Rebase(MigrateRebaseArgs { upstream: Some(ref u), package: None })
                if u == "release/1.2"
        ));
        assert!(Probe::try_parse_from(["fun", "rebase", "a", "b"]).is_err());
    }

    #[test]
    fn regenerate_parses_with_one_owner_or_none() {
        let probe = Probe::try_parse_from(["fun", "regenerate", "-p", "portfolio"])
            .expect("regenerate parses");
        assert!(matches!(
            probe.args.command,
            MigrateCommand::Regenerate(MigrateRegenerateArgs { package: Some(ref p) }) if p == "portfolio"
        ));
        let every = Probe::try_parse_from(["fun", "regenerate"]).expect("every owner");
        assert!(matches!(
            every.args.command,
            MigrateCommand::Regenerate(MigrateRegenerateArgs { package: None })
        ));
    }

    #[test]
    fn an_unknown_subcommand_is_refused() {
        assert!(Probe::try_parse_from(["fun", "rewind"]).is_err());
    }
}
