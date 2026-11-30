//! [`fun_in`]: the built `fun` run in a directory, unattended.

use std::path::Path;
use std::process::{Command, Output};

/// `fun <args>` run in `root`, piped, so it is unattended.
///
/// Offline, so a verb that ends in cargo never reaches the network, and without an inherited
/// `RUST_LOG`, so it logs at the level its own flags give.
///
/// # Panics
/// If `fun` cannot be spawned.
pub fn fun_in(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fun"))
        .args(args)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("RUST_LOG")
        .current_dir(root)
        .output()
        .unwrap_or_else(|error| panic!("spawn fun {args:?} in {}: {error}", root.display()))
}
