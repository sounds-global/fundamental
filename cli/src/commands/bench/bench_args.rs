//! [`BenchArgs`]: the arguments of `fun bench`, one layer or none.

use clap::Args;

use super::BenchCommand;

/// Arguments for `fun bench`. With no layer it counts instructions and checks the baseline.
#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub(crate) struct BenchArgs {
    /// The layer to run; instruction counts when none is named
    #[command(subcommand)]
    pub(crate) layer: Option<BenchCommand>,

    /// Rewrite this architecture's baseline from the counts instead of checking them; commit it with the reason
    #[arg(long)]
    pub(crate) save: bool,
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[derive(Debug, Parser)]
    struct Fun {
        #[command(flatten)]
        bench: BenchArgs,
    }

    fn parse(words: &[&str]) -> BenchArgs {
        Fun::try_parse_from(std::iter::once("bench").chain(words.iter().copied()))
            .expect("parses")
            .bench
    }

    #[test]
    fn no_layer_is_the_instruction_counts() {
        let args = parse(&[]);
        assert!(args.layer.is_none());
        assert!(!args.save);
        assert!(parse(&["--save"]).save);
    }

    #[test]
    fn save_before_a_layer_is_refused_rather_than_ignored() {
        let refused = Fun::try_parse_from(["bench", "--save", "wall"]);
        assert!(refused.is_err(), "{refused:?}");
        let instructions = parse(&["instructions", "--save"]).layer.expect("a layer");
        assert!(matches!(
            instructions,
            BenchCommand::Instructions { save: true }
        ));
    }

    #[test]
    fn each_layer_names_its_bench_target() {
        for (word, target) in [
            ("instructions", "instructions"),
            ("wall", "wall"),
            ("load", "load"),
            ("soak", "soak"),
            ("fault", "fault"),
        ] {
            let layer = parse(&[word]).layer.expect("a layer");
            assert_eq!(layer.target(), target);
        }
    }

    #[test]
    fn the_live_layers_pass_their_settings_to_the_program() {
        let load = parse(&["load", "--each", "5s", "--concurrency", "1,8"])
            .layer
            .expect("load");
        assert!(load.is_live());
        assert_eq!(
            load.program_args(),
            ["--each", "5s", "--concurrency", "1,8"]
        );
        let soak = parse(&["soak", "--duration", "10m"]).layer.expect("soak");
        assert_eq!(soak.program_args(), ["--duration", "10m"]);
        let fault = parse(&["fault"]).layer.expect("fault");
        assert_eq!(fault.program_args(), ["--writes", "300"]);
        assert!(!parse(&["wall"]).layer.expect("wall").is_live());
    }
}
