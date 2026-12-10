//! [`pinned_cargo_metadata`]: the workspace as cargo lists it, read offline from one manifest.

use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::helpers::read_metadata::read_metadata;
use crate::helpers::{MetadataFailure, WorkspaceManifest};

/// Like [`cargo_metadata`](crate::helpers::cargo_metadata()), but read offline from the manifest at
/// `root/Cargo.toml` itself rather than the first one cargo finds.
///
/// # Errors
/// [`MetadataFailure`] when cargo cannot start, exits non-zero or answers something that is not
/// JSON.
pub(crate) fn pinned_cargo_metadata(root: &Path) -> Result<Value, MetadataFailure> {
    read_metadata(&mut pinned_command(root), root)
}

fn pinned_command(root: &Path) -> Command {
    let mut command = Command::new("cargo");
    command
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .arg("--manifest-path")
        .arg(WorkspaceManifest::path_in(root))
        .current_dir(root);
    command
}

#[cfg(test)]
mod tests {
    use std::env::temp_dir;
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::*;
    use crate::helpers::target_directory;

    fn framework_root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
    }

    fn target_of(command: &mut Command) -> PathBuf {
        let metadata = read_metadata(command, framework_root()).expect("cargo answers");
        target_directory(&metadata).expect("it names a target directory")
    }

    #[test]
    fn the_command_is_offline_and_names_the_manifest_it_reads() {
        let command = pinned_command(framework_root());
        let args: Vec<OsString> = command.get_args().map(OsString::from).collect();
        assert!(args.contains(&OsString::from("--offline")), "{args:?}");
        assert!(args.contains(&OsString::from("--no-deps")), "{args:?}");
        let at = args
            .iter()
            .position(|arg| arg == "--manifest-path")
            .expect("a pinned manifest");
        assert_eq!(
            args[at + 1],
            OsString::from(WorkspaceManifest::path_in(framework_root()))
        );
    }

    #[test]
    fn the_pinned_read_names_where_the_build_goes() {
        let metadata = pinned_cargo_metadata(framework_root()).expect("cargo answers");
        assert!(target_directory(&metadata).is_some_and(|dir| dir.is_absolute()));
    }

    #[test]
    fn a_redirected_target_is_where_the_build_goes() {
        let redirected = temp_dir().join("fundamental-cargo-target-dir-probe");
        let mut command = pinned_command(framework_root());
        command.env("CARGO_TARGET_DIR", &redirected);
        assert_eq!(target_of(&mut command), redirected);
    }

    #[test]
    fn a_relative_redirect_resolves_against_the_workspace() {
        let mut command = pinned_command(framework_root());
        command.env("CARGO_TARGET_DIR", "elsewhere/target");
        let target = target_of(&mut command);
        assert!(target.is_absolute(), "{}", target.display());
        assert!(target.ends_with("elsewhere/target"), "{}", target.display());
    }

    #[test]
    fn a_directory_without_a_workspace_exits_non_zero() {
        let empty = tempfile::tempdir().expect("a directory");
        let failure = pinned_cargo_metadata(empty.path()).expect_err("no manifest, no answer");
        assert!(
            matches!(&failure, MetadataFailure::Exited { stderr, .. } if !stderr.is_empty()),
            "{failure:?}"
        );
    }
}
