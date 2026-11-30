//! [`generated_build_dir`]: where a generated project is built.

use std::env::var_os;
use std::path::{Path, PathBuf};

const GENERATED: &str = "generated-builds";

/// Nested inside the `target/` in play, so `cargo clean` still reaches it.
///
/// # Panics
/// If `project` has no file name, or if `CARGO_TARGET_DIR` is unset and the cli package's
/// manifest directory has no parent to hold the workspace `target/`.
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
