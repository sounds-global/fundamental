//! [`cargo_in_generated`] and [`fun_in_generated`]: cargo, or `fun`, run inside a generated
//! project.

use std::env::var_os;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const GENERATED: &str = "generated-builds";

/// Runs `cargo <args>` in the generated project at `project`, in a build directory of its own.
///
/// An inherited `CARGO_TARGET_DIR` would put every generated workspace in one directory,
/// each build invalidating the last. The project builds in `<target>/generated-builds/<name>`
/// instead, nested inside the `target/` in play, so `cargo clean` still reaches it.
///
/// # Panics
/// If cargo cannot be spawned, if `project` has no file name, or if `CARGO_TARGET_DIR` is unset
/// and the cli package's manifest directory has no parent to hold the workspace `target/`.
pub fn cargo_in_generated(project: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO"))
        .args(args)
        .current_dir(project)
        .env("CARGO_TARGET_DIR", generated_build_dir(project))
        .output()
        .unwrap_or_else(|error| panic!("spawn cargo {args:?} in {}: {error}", project.display()))
}

/// `fun <args>` in the generated project at `project`, building where [`cargo_in_generated`]
/// does.
///
/// A `fun` verb that ends in cargo builds the project, so it gets the project's build directory
/// of its own for the same reason. Offline, because the project's `fundamental` is a
/// git-over-SSH dependency cargo would fetch. The caller adds what else the verb needs and runs
/// it.
///
/// # Panics
/// As [`generated_build_dir`] does.
pub fn fun_in_generated(project: &Path, args: &[&str]) -> Command {
    let mut fun = Command::new(env!("CARGO_BIN_EXE_fun"));
    fun.args(args)
        .current_dir(project)
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_TARGET_DIR", generated_build_dir(project));
    fun
}

/// Where the generated project at `project` builds: `<target>/generated-builds/<name>`.
///
/// # Panics
/// As [`cargo_in_generated`] does.
pub fn generated_build_dir(project: &Path) -> PathBuf {
    let base = var_os("CARGO_TARGET_DIR").map_or_else(workspace_target, PathBuf::from);
    let name = project.file_name().unwrap_or_else(|| {
        panic!(
            "a generated project has a directory name: {}",
            project.display()
        )
    });
    base.join(GENERATED).join(name)
}

fn workspace_target() -> PathBuf {
    // From the manifest, not the working directory a test may have left.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the cli package sits inside the workspace root")
        .join("target")
}
