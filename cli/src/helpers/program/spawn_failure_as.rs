//! [`spawn_failure_as`]: give a start failure the variant a command keeps for it.

use std::io;

use crate::CliError;

/// `error` unchanged, except that a [`CliError::CommandSpawn`] becomes what `own` makes of its
/// I/O error, for a command whose start failure has a variant and code of its own.
pub(crate) fn spawn_failure_as(
    error: CliError,
    own: impl FnOnce(io::Error) -> CliError,
) -> CliError {
    match error {
        CliError::CommandSpawn { source, .. } => own(source),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;
    use std::process::Command;

    use super::*;
    use crate::helpers::program::{MISSING_PROGRAM, run_program};

    #[test]
    fn a_start_failure_becomes_the_commands_own_variant_keeping_its_cause() {
        let spawn = run_program("cargo", &mut Command::new(MISSING_PROGRAM))
            .expect_err("a missing program cannot start");
        let error = spawn_failure_as(spawn, |source| CliError::SeedSpawn {
            bin: "seed".to_owned(),
            source,
        });
        assert!(
            matches!(&error, CliError::SeedSpawn { bin, .. } if bin == "seed"),
            "{error:?}"
        );
        assert!(error.source().is_some_and(|cause| cause.is::<io::Error>()));
    }

    #[test]
    fn any_other_error_is_left_as_it_is() {
        let error = spawn_failure_as(CliError::CommandFailed { code: 2 }, |_| {
            panic!("it is not a start failure")
        });
        assert!(
            matches!(error, CliError::CommandFailed { code: 2 }),
            "{error:?}"
        );
    }
}
