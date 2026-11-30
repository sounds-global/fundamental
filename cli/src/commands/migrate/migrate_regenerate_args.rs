//! [`MigrateRegenerateArgs`]: the arguments of `fun migrate regenerate`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct MigrateRegenerateArgs {
    /// The owner crate whose files to rewrite; every owner in the workspace when omitted.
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
        args: MigrateRegenerateArgs,
    }

    #[test]
    fn regenerate_parses_with_one_owner_or_none() {
        let probe = Probe::try_parse_from(["fun", "-p", "portfolio"]).expect("regenerate parses");
        assert!(matches!(
            probe.args,
            MigrateRegenerateArgs { package: Some(ref p) } if p == "portfolio"
        ));
        let every = Probe::try_parse_from(["fun"]).expect("every owner");
        assert!(matches!(
            every.args,
            MigrateRegenerateArgs { package: None }
        ));
    }
}
