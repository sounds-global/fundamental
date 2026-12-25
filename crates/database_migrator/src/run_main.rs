//! [`run_main`] — everything a migrate binary does after its models and connections are known.

use std::borrow::Cow;
use std::process::ExitCode;

use fundamental_core::Error as _;
use fundamental_db::migration::MigrationError;
use tracing::{error, info, warn};

use crate::{KeysCommandError, MigrateCommand};

/// The exit status for a command line that names no subcommand this binary has.
const USAGE: u8 = 2;

/// The exit status of a `stale` that counted a stale value and of a `reseal` that was not
/// clean: the command ran, and a key cannot be retired yet.
const NOT_CLEAN: u8 = 3;

/// The line a command line this binary cannot run is answered with.
const USAGE_LINE: &str = "usage: migrate <apply | status | check | verify <base> | resolve <name> \
                          (--retry | --applied) --reason <text> | stale [--model <name>]... \
                          [--engine <sql | cql | typeql>] | reseal [--model <name>]... \
                          [--engine <sql | cql | typeql>] [--batch-size <n>] [--max-batches <n>]>";

/// Runs `run` for the subcommand `args` — the words after the binary's name — ask for, and
/// turns its outcome into an exit status.
///
/// An unknown or malformed subcommand prints the usage and exits `2`, never `0`; a failure is
/// logged once with its code, printed as `migrate failed [<code>]: …`, and exits `1`. When the
/// failure has a developer message that says more than its user-safe one, as a TypeDB refusal
/// listing the statements no migration makes, that follows on the next lines.
///
/// `stale` and `reseal` have a third outcome: they ran, and what they found is not clean
/// ([`KeysCommandError::Stale`], [`KeysCommandError::NotClean`]). That is printed as
/// `migrate <command> [<code>]: …` and exits `3`, so a pipeline can gate retiring a key on
/// `0` and still tell a finding from a broken run.
pub fn run_main<S: AsRef<str>>(
    args: &[S],
    run: impl FnOnce(MigrateCommand) -> Result<(), MigrationError>,
) -> ExitCode {
    let Some(command) = MigrateCommand::parse(args) else {
        let given: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
        eprintln!("{USAGE_LINE}; got {:?}", given.join(" "));
        return ExitCode::from(USAGE);
    };
    let word = command.word();
    let (exit, report) = outcome(word, run(command));
    if let Some(report) = report {
        eprintln!("{report}");
    }
    exit
}

/// The exit status for `result`, and the line a failure prints.
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
fn outcome(command: &str, result: Result<(), MigrationError>) -> (ExitCode, Option<String>) {
    match result {
        Ok(()) => {
            info!(command, "migrate finished");
            (ExitCode::SUCCESS, None)
        }
        Err(finding) if is_finding(finding.error_code()) => {
            let code = finding.error_code();
            warn!(command, code, finding = %finding, "migrate found keys that cannot be retired");
            let report = format!("migrate {command} [{code}]: {finding}");
            (ExitCode::from(NOT_CLEAN), Some(report))
        }
        Err(failure) => {
            let code = failure.error_code();
            let said = failure.to_string();
            let detail = failure
                .developer_message()
                .filter(|detail| *detail != said)
                .map(Cow::into_owned);
            error!(command, code, error = %failure, detail, "migrate failed");
            let report = match detail {
                Some(detail) => format!("migrate failed [{code}]: {said}\n{detail}"),
                None => format!("migrate failed [{code}]: {said}"),
            };
            (ExitCode::FAILURE, Some(report))
        }
    }
}

/// Whether `code` is a finding of `stale` or `reseal`, and no failure of the command.
fn is_finding(code: &str) -> bool {
    code == KeysCommandError::STALE || code == KeysCommandError::NOT_CLEAN
}

#[cfg(test)]
mod tests {
    use std::process::ExitCode;

    use fundamental_core::AnyError;
    use fundamental_db::migration::MigrationError;
    use fundamental_macros::Error;

    use super::{MigrateCommand, outcome, run_main};
    use crate::KeysCommandError;

    #[test]
    fn a_finding_of_stale_or_reseal_exits_three_and_is_not_called_a_failure() {
        let stale: MigrationError = AnyError::new(KeysCommandError::Stale { models: 2 }).into();
        let (exit, report) = outcome("stale", Err(stale));
        let report = report.expect("a finding is reported");
        assert_eq!(exit, ExitCode::from(3));
        assert!(
            report.starts_with("migrate stale [MIGRATE_KEYS_005]: 2 model(s) hold values"),
            "{report}"
        );

        let unclean: MigrationError =
            AnyError::new(KeysCommandError::NotClean { models: 1 }).into();
        let (exit, report) = outcome("reseal", Err(unclean));
        assert_eq!(exit, ExitCode::from(3));
        assert!(report.is_some_and(|said| said.starts_with("migrate reseal [MIGRATE_KEYS_006]: ")));
    }

    #[test]
    fn a_keys_command_that_cannot_run_is_a_failure_like_any_other() {
        let refused: MigrationError = AnyError::new(KeysCommandError::NoKeyManager {
            reason: "the settings name no key".to_owned(),
        })
        .into();
        let (exit, report) = outcome("reseal", Err(refused));
        assert_eq!(exit, ExitCode::FAILURE);
        assert!(report.is_some_and(|said| said.starts_with("migrate failed [MIGRATE_KEYS_002]: ")));
    }

    #[derive(Debug, Error)]
    enum Provisioning {
        #[error(
            code = "TEST_MIG_001",
            message = "the stream refused its configuration",
            status = 503
        )]
        StreamRefused,
        #[error(
            code = "TEST_MIG_002",
            message = "the models and their migrations disagree",
            developer_message = "run `fun migrate generate <name>` to write:\n{statement}",
            status = 409
        )]
        Pending { statement: String },
    }

    #[test]
    fn a_failure_with_more_to_tell_a_developer_prints_it_under_its_code() {
        let failure: MigrationError = AnyError::new(Provisioning::Pending {
            statement: "define attribute nick, value string;".to_owned(),
        })
        .into();
        let (_, report) = outcome("check", Err(failure));
        assert_eq!(
            report.as_deref(),
            Some(
                "migrate failed [TEST_MIG_002]: the models and their migrations disagree\n\
                 run `fun migrate generate <name>` to write:\n\
                 define attribute nick, value string;"
            )
        );
    }

    #[test]
    fn a_failure_with_one_message_prints_it_once() {
        let failure: MigrationError = AnyError::new(Provisioning::StreamRefused).into();
        let (_, report) = outcome("apply", Err(failure));
        assert_eq!(
            report.as_deref(),
            Some("migrate failed [TEST_MIG_001]: the stream refused its configuration")
        );
    }

    #[test]
    fn a_failure_raised_in_a_connection_expression_keeps_its_own_code() {
        // What `?` does to an `AnyError` inside a connection expression.
        let failure: MigrationError = AnyError::new(Provisioning::StreamRefused).into();
        let (exit, report) = outcome("apply", Err(failure));
        assert_eq!(exit, ExitCode::FAILURE);
        let report = report.expect("a failure is reported");
        assert!(
            report.starts_with("migrate failed [TEST_MIG_001]: "),
            "{report}"
        );
    }

    #[test]
    #[tracing_test::traced_test]
    fn a_failing_command_exits_non_zero_and_is_logged_once_with_its_code() {
        let exit = run_main(&["apply"], |_| {
            Err(AnyError::new(Provisioning::StreamRefused).into())
        });

        assert_eq!(exit, ExitCode::FAILURE);
        assert!(logs_contain("migrate failed"));
        assert!(logs_contain("TEST_MIG_001"));
        logs_assert(|lines| {
            match lines
                .iter()
                .filter(|line| line.contains("migrate failed"))
                .count()
            {
                1 => Ok(()),
                seen => Err(format!("the failure is logged once, not {seen} times")),
            }
        });
    }

    #[test]
    fn success_prints_nothing_and_exits_zero() {
        assert_eq!(outcome("status", Ok(())), (ExitCode::SUCCESS, None));
    }

    #[test]
    fn an_unknown_or_missing_command_runs_nothing_and_does_not_exit_zero() {
        for args in [
            &[][..],
            &["aply"],
            &[""],
            &["resolve", "0007_index_orders", "--skip", "--reason", "why"],
        ] {
            let mut ran = false;
            let exit = run_main(args, |_| {
                ran = true;
                Ok(())
            });
            assert_eq!(exit, ExitCode::from(2), "{args:?}");
            assert!(!ran, "{args:?} ran a command");
        }
    }

    #[test]
    fn verify_is_a_command() {
        let mut seen = None;
        let exit = run_main(&["verify", "main"], |command| {
            seen = Some(command);
            Ok(())
        });
        assert_eq!(exit, ExitCode::SUCCESS);
        assert_eq!(
            seen,
            Some(MigrateCommand::Verify {
                base: "main".to_owned()
            })
        );
    }

    #[test]
    fn the_named_command_is_the_one_run() {
        let mut seen = None;
        let exit = run_main(&["check"], |command| {
            seen = Some(command);
            Ok(())
        });
        assert_eq!(exit, ExitCode::SUCCESS);
        assert_eq!(seen, Some(MigrateCommand::Check));
    }
}
