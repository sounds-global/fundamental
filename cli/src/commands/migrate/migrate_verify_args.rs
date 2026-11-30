//! [`MigrateVerifyArgs`]: the arguments of `fun migrate verify`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct MigrateVerifyArgs {
    /// The app to verify; every app with a migration binary when omitted.
    #[arg(long)]
    pub app: Option<String>,
    /// The revision a database is upgraded from (default: `git merge-base HEAD origin/main`)
    #[arg(long)]
    pub base: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Probe {
        #[command(flatten)]
        args: MigrateVerifyArgs,
    }

    #[test]
    fn verify_parses_with_an_app_and_a_base_or_neither() {
        let probe = Probe::try_parse_from(["fun", "--app", "ops", "--base", "3953fc6"])
            .expect("verify parses");
        assert!(matches!(
            probe.args,
            MigrateVerifyArgs { app: Some(ref a), base: Some(ref b) }
                if a == "ops" && b == "3953fc6"
        ));
        let every = Probe::try_parse_from(["fun"]).expect("every app");
        assert!(matches!(
            every.args,
            MigrateVerifyArgs {
                app: None,
                base: None
            }
        ));
    }
}
