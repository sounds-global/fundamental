//! [`AddAppArgs`]: the arguments of `fun add app`.

use clap::Args;

use crate::Surface;

#[derive(Debug, Args)]
pub(crate) struct AddAppArgs {
    /// Name of the app to create (also its crate name, sanitized)
    pub name: String,
    /// Surfaces to generate, e.g. `--surfaces worker,socket` (skips the interactive selection)
    #[arg(long, value_delimiter = ',')]
    pub surfaces: Option<Vec<Surface>>,
    /// Port for the socket surface (default: a stable per-app offset from 9000)
    #[arg(long)]
    pub port: Option<u16>,
    /// Database engines to wire up, comma-separated: `none`, `sql`, `cql`, `typeql`, or several
    /// as `sql,typeql`
    #[arg(long, value_delimiter = ',')]
    pub db: Option<Vec<String>>,
    /// Which backend backs the `sync` surface's slice store when both are wired: `sql` or `cql`
    /// (TypeDB stores no slice)
    #[arg(long)]
    pub sync_store: Option<String>,
    /// Set up Tailwind CSS for the web surface
    #[arg(long)]
    pub tailwind: bool,
    /// The domains the app depends on, e.g. `--domain shared,billing`, when the project has several
    #[arg(long, value_name = "DOMAINS", value_delimiter = ',')]
    pub domain: Option<Vec<String>>,
    /// Skip all interactive prompts, taking defaults
    #[arg(long)]
    pub yes: bool,
}
