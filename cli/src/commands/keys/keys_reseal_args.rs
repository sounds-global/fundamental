//! [`KeysResealArgs`]: the arguments of `fun keys reseal`.

use clap::Args;

use super::KeysRunArgs;

#[derive(Debug, Args)]
pub(crate) struct KeysResealArgs {
    #[command(flatten)]
    pub(crate) run: KeysRunArgs,
    /// How many rows or instances one batch reads and rewrites (default 500)
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u64).range(1..))]
    pub(crate) batch_size: Option<u64>,
    /// Stop after this many batches per model; a later run goes on from there
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u64).range(1..))]
    pub(crate) max_batches: Option<u64>,
    /// Write nothing: count what a reseal would have to move, as `fun keys stale` does
    #[arg(long, conflicts_with_all = ["batch_size", "max_batches"])]
    pub(crate) dry_run: bool,
}

impl KeysResealArgs {
    /// The binary's command: `stale` for a dry run, which writes nothing.
    pub(crate) const fn command(&self) -> &'static str {
        if self.dry_run { "stale" } else { "reseal" }
    }

    /// The words the binary is run with.
    pub(crate) fn words(&self) -> Vec<String> {
        let mut words = self.run.words(self.command());
        if let Some(size) = self.batch_size {
            words.extend(["--batch-size".to_owned(), size.to_string()]);
        }
        if let Some(most) = self.max_batches {
            words.extend(["--max-batches".to_owned(), most.to_string()]);
        }
        words
    }
}
