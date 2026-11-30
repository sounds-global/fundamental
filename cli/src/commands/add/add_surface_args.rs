//! [`AddSurfaceArgs`]: the arguments of `fun add surface`.

use clap::Args;

use crate::Surface;

#[derive(Debug, Args)]
pub(crate) struct AddSurfaceArgs {
    /// The surface kind to add: `worker` or `socket`.
    pub kind: Surface,
    /// The app to add the surface to.
    #[arg(long, default_value = "main")]
    pub app: String,
    /// For the `web` surface: wire up Tailwind CSS
    #[arg(long)]
    pub tailwind: bool,
    /// For the `web` surface: the domains it depends on, e.g. `--domain shared,billing`, when
    /// the project has several
    #[arg(long, value_name = "DOMAINS", value_delimiter = ',')]
    pub domain: Option<Vec<String>>,
}
