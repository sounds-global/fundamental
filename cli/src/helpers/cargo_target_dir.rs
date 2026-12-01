use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Error as JsonError, Value, from_slice};
use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::WorkspaceManifest;

/// The directory cargo builds the workspace at `root` into, as `cargo metadata` resolves it.
///
/// # Errors
/// [`CliError::CommandSpawn`] when `cargo metadata` cannot be started, with the I/O error as its
/// cause; [`CliError::CargoMetadataFailed`] when it exits non-zero, answers something that is not
/// JSON or names no `target_directory`.
pub(crate) fn cargo_target_dir(root: &Path) -> Result<PathBuf, CliError> {
    target_directory_from(&mut metadata_command(root))
}

fn metadata_command(root: &Path) -> Command {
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

#[expect(
    clippy::cognitive_complexity,
    reason = "the span and events expand into branches"
)]
#[instrument(
    skip_all,
    fields(
        program = ?command.get_program(),
        args = ?command.get_args().collect::<Vec<_>>(),
    )
)]
fn target_directory_from(command: &mut Command) -> Result<PathBuf, CliError> {
    let output = command.output().map_err(|source| {
        warn!(error = %source, "cargo metadata could not be started");
        CliError::command_spawn("cargo metadata", source)
    })?;
    if !output.status.success() {
        return Err(metadata_failed(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            None,
        ));
    }
    let target = target_directory_in(&output.stdout)?;
    debug!(target = %target.display(), "the workspace builds here");
    Ok(target)
}

/// The `target_directory` that `cargo metadata` names in its answer, `stdout`.
fn target_directory_in(stdout: &[u8]) -> Result<PathBuf, CliError> {
    let metadata: Value = from_slice(stdout).map_err(|error| {
        metadata_failed(format!("its answer is not JSON: {error}"), Some(error))
    })?;
    metadata
        .get("target_directory")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| metadata_failed("no target_directory in its answer".to_owned(), None))
}

fn metadata_failed(reason: String, source: Option<JsonError>) -> CliError {
    warn!(%reason, "cargo metadata could not say where the build goes");
    CliError::CargoMetadataFailed { reason, source }
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;
    use std::io;
    use std::path::Path;
    use std::process::Command;

    use fundamental::Error as _;
    use serde_json::Error as JsonError;
    use tempfile::tempdir;

    use super::{metadata_command, target_directory_from};
    use crate::CliError;

    fn framework_root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
    }

    #[test]
    fn a_redirected_target_is_where_the_build_goes() {
        let redirected = std::env::temp_dir().join("fundamental-cargo-target-dir-probe");
        let mut command = metadata_command(framework_root());
        command.env("CARGO_TARGET_DIR", &redirected);
        assert_eq!(
            target_directory_from(&mut command).expect("cargo metadata answers"),
            redirected
        );
    }

    #[test]
    fn a_relative_redirect_resolves_against_the_workspace() {
        let mut command = metadata_command(framework_root());
        command.env("CARGO_TARGET_DIR", "elsewhere/target");
        let target = target_directory_from(&mut command).expect("cargo metadata answers");
        assert!(target.is_absolute(), "{}", target.display());
        assert!(target.ends_with("elsewhere/target"), "{}", target.display());
    }

    #[test]
    fn a_directory_without_a_workspace_is_a_failed_metadata_keeping_cargos_reason() {
        let empty = tempdir().expect("a directory");
        let error = target_directory_from(&mut metadata_command(empty.path()))
            .expect_err("no manifest, no answer");
        assert!(
            matches!(&error, CliError::CargoMetadataFailed { reason, source: None } if !reason.is_empty()),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_106");
        assert_eq!(error.http_status_code(), 500);
    }

    #[test]
    fn an_answer_that_is_not_json_keeps_the_parser_error_as_its_cause() {
        let mut command = Command::new("echo");
        command.arg("not json");
        let error = target_directory_from(&mut command).expect_err("echo answers no JSON");
        assert!(
            matches!(error, CliError::CargoMetadataFailed { .. }),
            "{error:?}"
        );
        assert!(
            error.source().is_some_and(|cause| cause.is::<JsonError>()),
            "{error:?}"
        );
    }

    #[test]
    fn an_answer_without_a_target_directory_is_a_failed_metadata() {
        let mut command = Command::new("echo");
        command.arg("{}");
        let error = target_directory_from(&mut command).expect_err("{} names no target");
        assert!(
            matches!(&error, CliError::CargoMetadataFailed { reason, source: None } if reason.contains("target_directory")),
            "{error:?}"
        );
    }

    #[test]
    fn a_cargo_that_cannot_start_is_a_command_spawn_keeping_its_cause() {
        let error = target_directory_from(&mut Command::new("fun-test-no-such-cargo"))
            .expect_err("a missing program cannot start");
        assert!(
            matches!(&error, CliError::CommandSpawn { bin, .. } if bin == "cargo metadata"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_032");
        assert!(
            error.source().is_some_and(|cause| cause.is::<io::Error>()),
            "{error:?}"
        );
    }
}
