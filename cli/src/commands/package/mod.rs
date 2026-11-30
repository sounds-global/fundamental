//! `fun package`: build an app for release and pack it into one verifiable tar.zst.

mod package_args;
mod run;
mod tree_entries;

pub use package_args::PackageArgs;
pub(crate) use run::run;
