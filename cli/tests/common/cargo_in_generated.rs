//! [`cargo_in_generated`]: cargo run inside a generated project.

use std::path::Path;
use std::process::{Command, Output};

use super::generated_build_dir;

/// Runs `cargo <args>` in the generated project at `project`, in a build directory of its own.
///
/// An inherited `CARGO_TARGET_DIR` would put every generated workspace in one directory,
/// each build invalidating the last.
///
/// # Panics
/// If cargo cannot be spawned.
pub fn cargo_in_generated(project: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO"))
        .args(args)
        .current_dir(project)
        .env("CARGO_TARGET_DIR", generated_build_dir(project))
        .output()
        .unwrap_or_else(|error| panic!("spawn cargo {args:?} in {}: {error}", project.display()))
}
