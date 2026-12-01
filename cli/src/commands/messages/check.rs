//! `fun messages check`: every crate's messages, judged by the project's policy.

use std::path::{Path, PathBuf};

use fundamental_messages_build::{Environment, Finding, Level, Policy, check};
use serde_json::Value;

use super::{MessagesArgs, MessagesCommand};
use crate::helpers::{MetadataFailure, cargo_metadata};
use crate::{CliError, CliResult, CommandContext};

/// The crates with a `locales/` folder beside their manifest, in name order; only `package` if named.
fn crates_with_messages(
    metadata: &serde_json::Value,
    package: Option<&str>,
) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|candidate| package.is_none_or(|wanted| candidate["name"] == wanted))
        .filter_map(|candidate| {
            let name = candidate["name"].as_str()?;
            let folder = Path::new(candidate["manifest_path"].as_str()?).parent()?;
            folder
                .join("locales")
                .is_dir()
                .then(|| (name.to_owned(), folder.to_path_buf()))
        })
        .collect();
    found.sort();
    found
}

fn judge(folder: &Path, environment: Environment) -> Result<Vec<Finding>, Vec<String>> {
    let policy = Policy::read(folder, environment).map_err(|problem| vec![problem])?;
    Ok(check(folder)?.findings(&policy))
}

/// What `cargo metadata` says of the workspace at `root`; cargo's own error when it exits non-zero.
fn workspace_metadata(root: &Path) -> CliResult<Value> {
    cargo_metadata(root).map_err(|failure| failure.into_cli_error(unreadable))
}

/// The unreadable messages a failure after cargo started comes to: cargo's own words when it
/// exited non-zero.
fn unreadable(failure: MetadataFailure) -> CliError {
    CliError::MessagesUnreadable {
        package: "the workspace".to_owned(),
        problems: match failure {
            MetadataFailure::Exited { stderr, .. } => stderr,
            other => other.to_string(),
        },
    }
}

/// Checks the messages of every crate in the workspace, or of the one named.
///
/// # Errors
/// [`CliError::MessagesUnreadable`] when they cannot be read; [`CliError::CommandSpawn`] when
/// `cargo metadata` cannot be started; [`CliError::MessagesRefused`] for an error.
pub(crate) fn run(args: MessagesArgs, ctx: CommandContext) -> CliResult<()> {
    let MessagesCommand::Check { package, ci } = args.command;
    let environment = if ci {
        Environment::Ci
    } else {
        Environment::detect()
    };
    let metadata = workspace_metadata(Path::new("."))?;
    let ui = ctx.ui();
    ui.section("Messages (check)");
    let mut errors = 0;
    for (name, folder) in crates_with_messages(&metadata, package.as_deref()) {
        let findings =
            judge(&folder, environment).map_err(|problems| CliError::MessagesUnreadable {
                package: name.clone(),
                problems: problems.join("; "),
            })?;
        if findings.is_empty() {
            ui.detail(format!("{name}: {}", ui.ok("complete")));
            continue;
        }
        ui.detail(format!("{name}: {}", ui.warn(&findings.len().to_string())));
        for finding in &findings {
            ui.note(finding);
        }
        errors += findings
            .iter()
            .filter(|finding| finding.level == Level::Error)
            .count();
    }
    if errors > 0 {
        return Err(CliError::MessagesRefused { count: errors });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use fundamental::Error as _;
    use serde_json::from_str;

    use super::*;

    #[test]
    fn a_cargo_that_exits_non_zero_is_unreadable_messages_carrying_its_standard_error() {
        let empty = tempfile::tempdir().expect("a folder");
        let error = workspace_metadata(empty.path()).expect_err("no manifest, no answer");
        let CliError::MessagesUnreadable { package, problems } = &error else {
            panic!("not unreadable messages: {error:?}");
        };
        assert_eq!(package, "the workspace");
        assert!(problems.contains("Cargo.toml"), "{problems}");
        assert_eq!(error.error_code(), "CLI_076");
        assert_eq!(error.http_status_code(), 500);
    }

    #[test]
    fn an_answer_that_is_not_json_is_unreadable_messages_naming_the_parse_error() {
        let parse = from_str::<Value>("not json").expect_err("not JSON");
        let error = unreadable(MetadataFailure::NotJson(parse));
        let CliError::MessagesUnreadable { package, problems } = &error else {
            panic!("not unreadable messages: {error:?}");
        };
        assert_eq!(package, "the workspace");
        assert!(problems.contains("unreadable"), "{problems}");
        assert_eq!(error.error_code(), "CLI_076");
    }

    #[test]
    fn only_a_crate_with_a_locales_folder_is_checked() {
        let root = tempfile::tempdir().expect("a folder");
        for (name, locales) in [("kept", true), ("plain", false)] {
            let folder = root.path().join(name);
            std::fs::create_dir_all(&folder).expect("the crate's folder");
            if locales {
                std::fs::create_dir_all(folder.join("locales/en")).expect("its locales");
            }
        }
        let manifest = |name: &str| {
            root.path()
                .join(name)
                .join("Cargo.toml")
                .to_string_lossy()
                .into_owned()
        };
        let metadata = serde_json::json!({ "packages": [
            { "name": "plain", "manifest_path": manifest("plain") },
            { "name": "kept", "manifest_path": manifest("kept") },
        ] });

        assert_eq!(
            crates_with_messages(&metadata, None),
            [("kept".to_owned(), root.path().join("kept"))]
        );
        assert!(crates_with_messages(&metadata, Some("plain")).is_empty());
    }
}
