//! `fun export`: write a web app as a static site any host can serve.

mod export_args;
mod run;

pub use export_args::ExportArgs;
pub(crate) use run::run;
