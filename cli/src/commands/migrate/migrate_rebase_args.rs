//! [`MigrateRebaseArgs`]: the arguments of `fun migrate rebase`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct MigrateRebaseArgs {
    /// The branch to rebase on, such as `release/1.2` (default: the tip of `origin/main`)
    pub upstream: Option<String>,
    /// The owner crate to rebase; every owner in the workspace when omitted.
    #[arg(long, short = 'p')]
    pub package: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Probe {
        #[command(flatten)]
        args: MigrateRebaseArgs,
    }

    #[test]
    fn rebase_parses_with_an_upstream_and_an_owner_or_neither() {
        let probe = Probe::try_parse_from(["fun", "-p", "newsroom"]).expect("rebase");
        assert!(matches!(
            probe.args,
            MigrateRebaseArgs { upstream: None, package: Some(ref p) } if p == "newsroom"
        ));
        let named = Probe::try_parse_from(["fun", "release/1.2"]).expect("an upstream");
        assert!(matches!(
            named.args,
            MigrateRebaseArgs { upstream: Some(ref u), package: None } if u == "release/1.2"
        ));
        assert!(Probe::try_parse_from(["fun", "a", "b"]).is_err());
    }
}
