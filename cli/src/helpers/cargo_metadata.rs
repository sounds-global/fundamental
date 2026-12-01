//! [`cargo_metadata`]: the one place the CLI asks cargo about a workspace.

use std::fmt::{self, Display, Formatter};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Error as JsonError, Value, from_slice};
use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::WorkspaceManifest;

/// Why `cargo metadata` gave no answer.
///
/// Each variant was logged once, with its context, where it happened; a caller maps it to its own
/// error and does not log it again.
#[derive(Debug)]
pub(crate) enum MetadataFailure {
    /// `cargo` could not be started.
    CouldNotStart(io::Error),
    /// `cargo metadata` ran and exited non-zero (`code` is `None` when a signal ended it).
    Exited {
        /// The exit code, when it left one.
        code: Option<i32>,
        /// What it wrote to standard error, trimmed.
        stderr: String,
    },
    /// `cargo metadata` exited zero and answered something that is not JSON.
    NotJson(JsonError),
}

impl MetadataFailure {
    /// The [`CliError`] for this failure: [`CliError::CommandSpawn`] when cargo could not start,
    /// otherwise what `after_start` makes of it, so each command keeps its own code.
    pub(crate) fn into_cli_error(self, after_start: impl FnOnce(Self) -> CliError) -> CliError {
        match self {
            Self::CouldNotStart(source) => CliError::command_spawn("cargo metadata", source),
            other => after_start(other),
        }
    }
}

impl Display for MetadataFailure {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::CouldNotStart(error) => write!(f, "cargo metadata could not be started: {error}"),
            Self::Exited {
                code: Some(code),
                stderr,
            } => write!(f, "cargo metadata failed (exit {code}): {stderr}"),
            Self::Exited { code: None, stderr } => {
                write!(f, "cargo metadata failed (no exit code): {stderr}")
            }
            Self::NotJson(error) => write!(f, "cargo metadata is unreadable: {error}"),
        }
    }
}

/// The answer of `cargo metadata --format-version 1` for the workspace at `root`, with the
/// dependency graph when `dependencies` is set and without it (`--no-deps`) otherwise.
///
/// # Errors
/// [`MetadataFailure`] when cargo cannot start, exits non-zero or answers something that is not
/// JSON.
pub(crate) fn cargo_metadata(root: &Path, dependencies: bool) -> Result<Value, MetadataFailure> {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args(["metadata", "--format-version", "1"]);
    if !dependencies {
        command.arg("--no-deps");
    }
    read(&mut command, root, dependencies)
}

/// Like [`cargo_metadata`] without dependencies, but read offline from the manifest at
/// `root/Cargo.toml` itself rather than the first one cargo finds.
///
/// # Errors
/// As [`cargo_metadata`].
pub(crate) fn pinned_cargo_metadata(root: &Path) -> Result<Value, MetadataFailure> {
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
    read(&mut command, root, false)
}

/// The `target_directory` an answer of `cargo metadata` names.
pub(crate) fn target_directory(metadata: &Value) -> Option<PathBuf> {
    metadata
        .get("target_directory")
        .and_then(Value::as_str)
        .map(PathBuf::from)
}

#[expect(
    clippy::cognitive_complexity,
    reason = "the span and events expand into branches"
)]
#[instrument(
    skip_all,
    fields(
        program = ?command.get_program(),
        root = %root.display(),
        dependencies = dependencies,
    )
)]
fn read(command: &mut Command, root: &Path, dependencies: bool) -> Result<Value, MetadataFailure> {
    let output = command.output().map_err(|error| {
        warn!(%error, "cargo metadata could not be started");
        MetadataFailure::CouldNotStart(error)
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let code = output.status.code();
        warn!(?code, %stderr, "cargo metadata exited non-zero");
        return Err(MetadataFailure::Exited { code, stderr });
    }
    let metadata = from_slice(&output.stdout).map_err(|error| {
        warn!(%error, "cargo metadata answered something that is not JSON");
        MetadataFailure::NotJson(error)
    })?;
    debug!("cargo metadata answered");
    Ok(metadata)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use tempfile::tempdir;

    use super::*;
    use crate::helpers::logged;

    fn framework_root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
    }

    fn probe() -> &'static Path {
        Path::new(".")
    }

    #[test]
    fn a_cargo_that_cannot_start_keeps_its_io_error() {
        let (failure, logs) =
            logged(|| read(&mut Command::new("fun-test-no-such-cargo"), probe(), false));
        let Err(MetadataFailure::CouldNotStart(error)) = failure else {
            panic!("not a start failure: {failure:?}");
        };
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(logs.contains("could not be started"), "{logs}");
    }

    #[test]
    fn a_start_failure_is_a_command_spawn_whatever_the_command_does_after_it() {
        let missing = io::Error::new(io::ErrorKind::NotFound, "missing");
        let error = MetadataFailure::CouldNotStart(missing)
            .into_cli_error(|_| panic!("a start failure is not an after-start one"));
        assert!(
            matches!(&error, CliError::CommandSpawn { bin, .. } if bin == "cargo metadata"),
            "{error:?}"
        );
    }

    #[test]
    fn a_non_zero_exit_keeps_its_code_and_standard_error() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo no manifest >&2; exit 3"]);
        let (failure, logs) = logged(|| read(&mut command, probe(), true));
        let Err(MetadataFailure::Exited { code, stderr }) = failure else {
            panic!("not an exit: {failure:?}");
        };
        assert_eq!(code, Some(3));
        assert_eq!(stderr, "no manifest");
        assert!(logs.contains("exited non-zero"), "{logs}");
    }

    #[test]
    fn an_answer_that_is_not_json_keeps_the_parser_error() {
        let mut command = Command::new("echo");
        command.arg("not json");
        let (failure, logs) = logged(|| read(&mut command, probe(), true));
        assert!(
            matches!(failure, Err(MetadataFailure::NotJson(_))),
            "{failure:?}"
        );
        assert!(logs.contains("not JSON"), "{logs}");
    }

    #[test]
    fn a_directory_without_a_workspace_exits_non_zero_with_cargos_reason() {
        let empty = tempdir().expect("a directory");
        let failure = cargo_metadata(empty.path(), false).expect_err("no manifest, no answer");
        assert!(
            matches!(&failure, MetadataFailure::Exited { stderr, .. } if !stderr.is_empty()),
            "{failure:?}"
        );
    }

    #[test]
    fn a_good_answer_without_dependencies_lists_only_the_workspace() {
        let metadata = cargo_metadata(framework_root(), false).expect("cargo answers");
        assert!(metadata["resolve"].is_null(), "no dependency graph");
        assert!(target_directory(&metadata).is_some());
    }

    #[test]
    fn a_good_answer_with_dependencies_carries_the_resolved_graph() {
        let metadata = cargo_metadata(framework_root(), true).expect("cargo answers");
        assert!(
            metadata["resolve"]["nodes"].is_array(),
            "a dependency graph"
        );
    }

    #[test]
    fn the_pinned_read_names_where_the_build_goes() {
        let metadata = pinned_cargo_metadata(framework_root()).expect("cargo answers");
        assert!(target_directory(&metadata).is_some_and(|dir| dir.is_absolute()));
    }

    #[test]
    fn an_answer_without_a_target_directory_names_none() {
        assert_eq!(target_directory(&serde_json::json!({})), None);
    }
}
