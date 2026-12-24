//! [`MigrateResolveArgs`]: the arguments of `fun migrate resolve`.

use clap::{ArgGroup, Args};

#[derive(Debug, Args)]
#[command(group(ArgGroup::new("act").required(true).args(["retry", "applied"])))]
pub(crate) struct MigrateResolveArgs {
    /// The failed migration, as `fun migrate status` names it.
    pub name: String,
    /// Run the failed step and every step after it again.
    #[arg(long)]
    pub retry: bool,
    /// Record it applied: refused unless the live catalog shows everything it makes.
    #[arg(long)]
    pub applied: bool,
    /// Why, as the resolution record keeps it.
    #[arg(long)]
    pub reason: String,
    /// The app whose `migrate` binary to run (default: the one app that has one).
    #[arg(long)]
    pub app: Option<String>,
    /// The migration binary name; defaults to `<app>-migrate`, falling back to `migrate`.
    #[arg(long)]
    pub bin: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Probe {
        #[command(flatten)]
        args: MigrateResolveArgs,
    }

    #[test]
    fn resolve_takes_one_act_and_a_reason() {
        let probe = Probe::try_parse_from([
            "fun",
            "0007_index_orders",
            "--retry",
            "--reason",
            "timeout at peak",
            "--app",
            "ops",
        ])
        .expect("resolve parses");
        assert!(matches!(
            probe.args,
            MigrateResolveArgs { ref name, retry: true, applied: false, ref reason, app: Some(ref app), .. }
                if name == "0007_index_orders" && reason == "timeout at peak" && app == "ops"
        ));
    }

    #[test]
    fn resolve_without_exactly_one_act_and_a_reason_is_refused() {
        for refused in [
            &["fun", "a", "--reason", "why"][..],
            &["fun", "a", "--retry", "--applied", "--reason", "why"],
            &["fun", "a", "--retry"],
            &["fun", "a", "--rolled-back", "--reason", "why"],
            &["fun", "--retry", "--reason", "why"],
        ] {
            assert!(Probe::try_parse_from(refused).is_err(), "{refused:?}");
        }
    }
}
