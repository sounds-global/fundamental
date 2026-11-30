//! [`DevArgs`]: the arguments of `fun dev`.

use std::path::PathBuf;

use clap::Args;

use crate::commands::build::native::NativePlatform;

/// Arguments for `fun dev`.
#[derive(Debug, Args)]
#[expect(clippy::struct_excessive_bools, reason = "readability baseline")]
pub struct DevArgs {
    /// The apps to run, or one app and some of its surfaces (`fun dev main web`; `native` runs alone)
    #[arg(value_name = "APP|SURFACE")]
    pub(super) targets: Vec<String>,

    /// Build and run with the release profile.
    #[arg(long)]
    pub(super) release: bool,

    /// Watch the sources and rebuild and restart on change (default; `--watch false` builds once)
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    pub(super) watch: bool,

    /// Build once, run, and supervise without rebuilding; the later of this and `--watch` wins
    #[arg(long, overrides_with = "watch")]
    pub(super) no_watch: bool,

    /// Extra directories to watch beyond `domain/`, `crates/` and `apps/` (repeatable)
    #[arg(long = "watch-path", value_name = "PATH")]
    pub(super) watch_paths: Vec<PathBuf>,

    /// Milliseconds the tree must be quiet before a change triggers a rebuild.
    #[arg(long, default_value_t = 250)]
    pub(super) debounce: u64,

    /// Seconds a restarting app may take to drain before it is killed.
    #[arg(long, default_value_t = 10)]
    pub(super) grace: u64,

    /// Print the exact cargo selection this would build, to share with scripts and CI, and exit
    #[arg(long)]
    pub(super) print_cargo_args: bool,

    /// Where to run the native surface (with `native`; default: desktop).
    #[arg(long, value_enum, default_value_t = NativePlatform::Desktop)]
    pub(super) platform: NativePlatform,

    /// The device or simulator for a mobile run (default: the Tauri CLI's own picker)
    #[arg(long)]
    pub(super) device: Option<String>,

    /// Serve as the local lane with this label (`fun local`); CI names its clone `ci`
    #[arg(long, env = "FUN_LOCAL_LABEL")]
    pub(super) local_label: Option<String>,
}

impl DevArgs {
    pub(super) fn watching(&self) -> bool {
        self.watch && !self.no_watch
    }
}

#[cfg(test)]
mod tests {
    use super::DevArgs;
    use clap::Parser;

    #[derive(Parser)]
    struct Probe {
        #[command(flatten)]
        dev: DevArgs,
    }

    fn watching(argv: &[&str]) -> bool {
        Probe::try_parse_from(std::iter::once("dev").chain(argv.iter().copied()))
            .expect("the command line parses")
            .dev
            .watching()
    }

    #[test]
    fn watching_is_the_default_and_both_spellings_turn_it_off() {
        assert!(watching(&[]));
        assert!(watching(&["--watch", "true"]));
        assert!(!watching(&["--watch", "false"]));
        assert!(!watching(&["--no-watch"]));
    }

    #[test]
    fn the_later_of_watch_and_no_watch_wins() {
        assert!(watching(&["--no-watch", "--watch", "true"]));
        assert!(!watching(&["--watch", "true", "--no-watch"]));
    }
}
