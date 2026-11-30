//! [`BenchCommand`]: the layers `fun bench` runs, one per bench target.

use clap::Subcommand;

/// One layer of the benchmarks, each a bench target of the same name in a workspace package.
#[derive(Debug, Subcommand)]
pub(crate) enum BenchCommand {
    /// Each hot path's instruction count under callgrind, checked against `benches/baseline/<arch>.json`
    Instructions {
        /// Rewrite the baseline from the counts instead of checking them
        #[arg(long)]
        save: bool,
    },
    /// The same hot paths timed by criterion
    Wall,
    /// The app on a real database and NATS at rising concurrency: throughput and latency percentiles
    Load {
        /// How long each step is measured (`20s`, `1m`)
        #[arg(long, default_value = "20s")]
        each: String,
        /// The concurrency of each step
        #[arg(long, default_value = "1,8,32,128")]
        concurrency: String,
    },
    /// The load mix held for a duration while memory is sampled
    Soak {
        /// How long the soak runs (`10m`, `1h`)
        #[arg(long, default_value = "10m")]
        duration: String,
    },
    /// Writes through a database restart, a NATS outage and a network partition, each found once
    Fault {
        /// How many numbered writes each fault run makes
        #[arg(long, default_value_t = 300)]
        writes: u64,
    },
}

impl BenchCommand {
    pub(crate) fn target(&self) -> &'static str {
        match self {
            Self::Instructions { .. } => "instructions",
            Self::Wall => "wall",
            Self::Load { .. } => "load",
            Self::Soak { .. } => "soak",
            Self::Fault { .. } => "fault",
        }
    }

    /// Whether it drives live engines, and so builds with the `bench-live` profile.
    pub(crate) fn is_live(&self) -> bool {
        matches!(
            self,
            Self::Load { .. } | Self::Soak { .. } | Self::Fault { .. }
        )
    }

    pub(crate) fn program_args(&self) -> Vec<String> {
        match self {
            Self::Instructions { .. } => vec!["--save-summary=json".to_owned()],
            Self::Wall => Vec::new(),
            Self::Load { each, concurrency } => vec![
                "--each".to_owned(),
                each.clone(),
                "--concurrency".to_owned(),
                concurrency.clone(),
            ],
            Self::Soak { duration } => vec!["--duration".to_owned(), duration.clone()],
            Self::Fault { writes } => vec!["--writes".to_owned(), writes.to_string()],
        }
    }
}
