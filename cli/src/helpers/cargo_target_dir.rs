use std::path::{Path, PathBuf};

use serde_json::Value;
use tracing::{debug, warn};

use crate::CliError;
use crate::helpers::{MetadataFailure, pinned_cargo_metadata, target_directory};

/// The directory cargo builds the workspace at `root` into, as `cargo metadata` resolves it.
///
/// # Errors
/// [`CliError::CommandSpawn`] when `cargo metadata` cannot be started, with the I/O error as its
/// cause; [`CliError::CargoMetadataFailed`] when it exits non-zero, answers something that is not
/// JSON or names no `target_directory`.
pub(crate) fn cargo_target_dir(root: &Path) -> Result<PathBuf, CliError> {
    target_dir_in(pinned_cargo_metadata(root))
}

fn target_dir_in(answer: Result<Value, MetadataFailure>) -> Result<PathBuf, CliError> {
    let metadata = answer.map_err(failure_error)?;
    let target = target_directory(&metadata).ok_or_else(|| {
        warn!("cargo metadata names no target_directory");
        CliError::CargoMetadataFailed {
            reason: "no target_directory in its answer".to_owned(),
            source: None,
        }
    })?;
    debug!(target = %target.display(), "the workspace builds here");
    Ok(target)
}

fn failure_error(failure: MetadataFailure) -> CliError {
    failure.into_cli_error(|failure| match failure {
        MetadataFailure::NotJson(error) => CliError::CargoMetadataFailed {
            reason: format!("its answer is not JSON: {error}"),
            source: Some(error),
        },
        MetadataFailure::Exited { stderr, .. } => CliError::CargoMetadataFailed {
            reason: stderr,
            source: None,
        },
        other => CliError::CargoMetadataFailed {
            reason: other.to_string(),
            source: None,
        },
    })
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;
    use std::io;
    use std::process::Command;

    use fundamental::Error as _;
    use serde_json::{Error as JsonError, from_str, json};
    use tempfile::tempdir;

    use super::*;
    use crate::helpers::program::{MISSING_PROGRAM, run_program};

    #[test]
    fn a_directory_without_a_workspace_is_a_failed_metadata_keeping_cargos_reason() {
        let empty = tempdir().expect("a directory");
        let error = cargo_target_dir(empty.path()).expect_err("no manifest, no answer");
        assert!(
            matches!(&error, CliError::CargoMetadataFailed { reason, source: None } if !reason.is_empty()),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_106");
        assert_eq!(error.http_status_code(), 500);
    }

    #[test]
    fn an_answer_that_is_not_json_keeps_the_parser_error_as_its_cause() {
        let parse = from_str::<Value>("not json").expect_err("not JSON");
        let error = target_dir_in(Err(MetadataFailure::NotJson(parse))).expect_err("no JSON");
        assert!(
            matches!(error, CliError::CargoMetadataFailed { .. }),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_106");
        assert!(
            error.source().is_some_and(|cause| cause.is::<JsonError>()),
            "{error:?}"
        );
    }

    #[test]
    fn an_answer_without_a_target_directory_is_a_failed_metadata() {
        let error = target_dir_in(Ok(json!({}))).expect_err("{} names no target");
        assert!(
            matches!(&error, CliError::CargoMetadataFailed { reason, source: None } if reason.contains("target_directory")),
            "{error:?}"
        );
    }

    #[test]
    fn a_cargo_that_cannot_start_is_a_command_spawn_keeping_its_cause() {
        let missing = run_program("cargo metadata", &mut Command::new(MISSING_PROGRAM))
            .expect_err("a missing program cannot start");
        let error = target_dir_in(Err(MetadataFailure::CouldNotStart(missing)))
            .expect_err("a missing program cannot start");
        assert!(
            matches!(&error, CliError::CommandSpawn { bin, .. } if bin == "cargo metadata"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_032");
        assert_eq!(error.http_status_code(), 500);
        assert!(
            error.source().is_some_and(|cause| cause.is::<io::Error>()),
            "{error:?}"
        );
    }

    #[test]
    fn a_named_target_directory_is_where_the_build_goes() {
        let target = target_dir_in(Ok(json!({"target_directory": "/work/target"})))
            .expect("the answer names it");
        assert_eq!(target, Path::new("/work/target"));
    }
}
