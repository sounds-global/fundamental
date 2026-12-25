//! `fun keys stale` and `fun keys reseal`: the app's `migrate` binary, run for the encrypted
//! fields of its models, where the models, the connections and the key manager are.

use super::KeysRunArgs;
use crate::commands::migrate::spawn_migrate_binary;
use crate::{CliError, CliResult, CommandContext};

/// The status the binary exits with when its command ran and what it found is not clean:
/// values are stale, or a reseal left some.
const NOT_CLEAN: i32 = 3;

/// Runs the binary's `command` (`stale` or `reseal`) with `words`, for the app `args` choose
/// the way `fun migrate` chooses it, and reads its exit status. The binary prints one line
/// per model and a total; they pass through.
///
/// # Errors
/// [`CliError::KeysStale`] when `stale` counted a stale value, [`CliError::ResealNotClean`]
/// when a reseal left one, [`CliError::KeysCommandFailed`] for any other failure of the
/// binary, and what choosing and starting it gives: [`CliError::NoMigrator`],
/// [`CliError::AmbiguousMigrateApp`], [`CliError::AppBinMissing`], [`CliError::MigrateSpawn`].
pub(super) fn run_binary(
    command: &'static str,
    args: &KeysRunArgs,
    words: &[String],
    ctx: &CommandContext,
) -> CliResult<()> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let heading = format!("Keys ({command})");
    let app = args.app.as_deref();
    let status = spawn_migrate_binary(app, args.bin.as_deref(), &heading, &words, ctx)?;
    verdict(command, status.code())
}

/// What the binary's exit `code` means for `command`; `None` is a binary a signal ended.
fn verdict(command: &'static str, code: Option<i32>) -> CliResult<()> {
    match (code, command) {
        (Some(0), _) => Ok(()),
        (Some(NOT_CLEAN), "stale") => Err(CliError::KeysStale),
        (Some(NOT_CLEAN), _) => Err(CliError::ResealNotClean),
        (code, _) => Err(CliError::KeysCommandFailed {
            command: command.to_owned(),
            code: code.unwrap_or(1),
        }),
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::verdict;
    use crate::CliError;

    #[test]
    fn a_clean_run_is_no_error() {
        assert!(verdict("stale", Some(0)).is_ok());
        assert!(verdict("reseal", Some(0)).is_ok());
    }

    #[test]
    fn exit_three_is_a_finding_named_for_its_command() {
        let stale = verdict("stale", Some(3)).expect_err("values are stale");
        let unclean = verdict("reseal", Some(3)).expect_err("values were left");
        assert_eq!(
            (stale.error_code(), unclean.error_code()),
            ("CLI_130", "CLI_131")
        );
        assert!(stale.to_string().contains("fun keys reseal"), "{stale}");
        assert_ne!((stale.exit_code(), unclean.exit_code()), (0, 0));
    }

    #[test]
    fn any_other_exit_is_a_failure_that_carries_the_code() {
        for code in [Some(1), Some(2), Some(101), None] {
            let failed = verdict("reseal", code).expect_err("the binary failed");
            assert_eq!(failed.error_code(), "CLI_132", "{code:?}");
            let carried = code.unwrap_or(1);
            assert!(
                matches!(&failed, CliError::KeysCommandFailed { command, code } if command == "reseal" && *code == carried),
                "{failed:?}"
            );
        }
    }
}
