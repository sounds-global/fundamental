//! [`read_metadata`]: run a `cargo metadata` command and read its answer.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, from_slice};
use tracing::{debug, instrument};

use crate::helpers::{MetadataFailure, capture_program};

/// What `command`, a `cargo metadata` run at `root`, answers.
///
/// Every failure is logged at `debug!` here with its cause; the caller that handles it logs it
/// once, with its whole chain.
///
/// # Errors
/// [`MetadataFailure`] when the command cannot start, exits non-zero or answers something that is
/// not JSON.
#[expect(
    clippy::cognitive_complexity,
    reason = "the span and events expand into branches"
)]
#[instrument(
    skip_all,
    fields(
        program = ?command.get_program(),
        args = ?command.get_args().collect::<Vec<_>>(),
        root = %root.display(),
    )
)]
pub(super) fn read_metadata(command: &mut Command, root: &Path) -> Result<Value, MetadataFailure> {
    let output = capture_program("cargo metadata", command).map_err(|error| {
        debug!(%error, "cargo metadata could not be started");
        MetadataFailure::CouldNotStart(error)
    })?;
    if !output.status.success() {
        return Err(MetadataFailure::Exited {
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    let metadata = from_slice(&output.stdout).map_err(|error| {
        debug!(%error, "cargo metadata answered something that is not JSON");
        MetadataFailure::NotJson(error)
    })?;
    debug!("cargo metadata answered");
    Ok(metadata)
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;
    use std::io;

    use super::*;
    use crate::helpers::logged;

    fn probe() -> &'static Path {
        Path::new(".")
    }

    #[test]
    fn a_cargo_that_cannot_start_keeps_its_io_error() {
        let (failure, logs) =
            logged(|| read_metadata(&mut Command::new("fun-test-no-such-cargo"), probe()));
        let Err(MetadataFailure::CouldNotStart(error)) = failure else {
            panic!("not a start failure: {failure:?}");
        };
        let cause = error
            .source()
            .and_then(|cause| cause.downcast_ref::<io::Error>());
        assert!(
            cause.is_some_and(|cause| cause.kind() == io::ErrorKind::NotFound),
            "{error:?}"
        );
        assert!(logs.contains("could not be started"), "{logs}");
    }

    #[test]
    fn a_non_zero_exit_keeps_its_code_and_standard_error() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo no manifest >&2; exit 3"]);
        let (failure, logs) = logged(|| read_metadata(&mut command, probe()));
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
        let (failure, logs) = logged(|| read_metadata(&mut command, probe()));
        assert!(
            matches!(failure, Err(MetadataFailure::NotJson(_))),
            "{failure:?}"
        );
        assert!(logs.contains("not JSON"), "{logs}");
    }

    #[test]
    fn a_json_answer_is_read() {
        let mut command = Command::new("echo");
        command.arg("{\"target_directory\": \"/t\"}");
        let metadata = read_metadata(&mut command, probe()).expect("echo answers JSON");
        assert_eq!(metadata["target_directory"], "/t");
    }
}
