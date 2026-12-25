//! [`NewArgs`]: the arguments of `fun new`.

use std::path::PathBuf;

use clap::Args;

use crate::Surface;

#[derive(Debug, Args)]
pub(crate) struct NewArgs {
    /// Name of the project to create (prompted for when omitted)
    pub name: Option<String>,
    /// Path to the project directory; it may exist already, even as a git repository, when it
    /// holds none of the files `fun new` writes
    pub path: Option<PathBuf>,
    /// Name of the domain crate, created at `domain/<name>/` (default: the project name)
    #[arg(long)]
    pub domain: Option<String>,
    /// What the domain is set up for, e.g. `--with models,actions,slices`; `none` for a bare crate
    /// (prompted for when omitted; unattended, none)
    #[arg(long, value_name = "CONTENTS", value_delimiter = ',')]
    pub with: Option<Vec<String>>,
    /// Surfaces to generate, e.g. `--surfaces worker,socket`; an empty list makes a domain-only library
    #[arg(long, value_delimiter = ',')]
    pub surfaces: Option<Vec<Surface>>,
    /// Name of the app to create when surfaces are selected (default `main`)
    #[arg(long)]
    pub app: Option<String>,
    /// Port for the socket surface (default 9000)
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
    /// Skip all interactive prompts, taking defaults (no `--surfaces`: a domain-only library)
    #[arg(long)]
    pub yes: bool,
}
