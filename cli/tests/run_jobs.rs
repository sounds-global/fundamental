//! `fun run` finds the `jobs:` namespace an app's `commands` binary serves, from the sources.

mod common;

use std::fs;
use std::path::Path;
use std::process::Output;

use common::fun_in;
use serde_json::{Value, from_slice};
use tempfile::TempDir;

/// A `commands` binary that lists the framework's jobs command and one of its own.
const COMMANDS: &str = r#"
use fundamental::command;
use fundamental::command::{CommandArgs, CommandError};
use fundamental::jobs::{JobsContext, ManualJobs};

struct Commands {
    jobs: ManualJobs,
}

impl JobsContext for Commands {
    fn jobs(&self) -> &ManualJobs {
        &self.jobs
    }
}

#[command(namespace = "app", description = "Say hello")]
async fn hello(_ctx: &Commands, _args: CommandArgs) -> Result<(), CommandError> {
    Ok(())
}

fundamental::commands_main! {
    context = Commands::connect().await,
    commands = [hello, fundamental::jobs::jobs],
}
"#;

/// A project at `root` whose `apps` each have that `commands` binary, its own command in a
/// namespace named after the app.
fn project(root: &Path, apps: &[&str]) {
    fs::write(root.join("fun.toml"), "[project]\n").expect("write fun.toml");
    for app in apps {
        let bin = root.join("apps").join(app).join("src").join("bin");
        fs::create_dir_all(&bin).expect("create the bin directory");
        let source = COMMANDS.replace("namespace = \"app\"", &format!("namespace = \"{app}\""));
        fs::write(bin.join("commands.rs"), source).expect("write commands.rs");
    }
}

fn said(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn the_list_shows_the_jobs_namespace_an_app_serves_without_building_it() {
    let tmp = TempDir::new().expect("a temporary directory");
    project(tmp.path(), &["worker"]);

    let listed = fun_in(tmp.path(), &["run", "--list"]);

    let said = said(&listed);
    assert!(listed.status.success(), "{said}");
    assert!(said.contains("jobs:<name>"), "{said}");
    assert!(said.contains("--subject <id>"), "{said}");
    assert!(said.contains("worker:hello"), "{said}");
    assert!(said.contains("2 addresses in 2 namespaces"), "{said}");
}

#[test]
fn the_json_list_names_the_jobs_namespace_as_the_binary_registers_it() {
    let tmp = TempDir::new().expect("a temporary directory");
    project(tmp.path(), &["worker"]);

    let listed = fun_in(tmp.path(), &["run", "--list", "--json", "jobs"]);

    assert!(listed.status.success(), "{}", said(&listed));
    let rows: Value = from_slice(&listed.stdout).expect("the list is JSON");
    assert_eq!(rows.as_array().map(Vec::len), Some(1), "{rows}");
    assert_eq!(rows[0]["address"], "jobs:*");
    assert_eq!(rows[0]["app"], "worker");
}

#[test]
fn a_job_of_a_namespace_two_apps_serve_is_refused_until_the_app_is_named() {
    let tmp = TempDir::new().expect("a temporary directory");
    project(tmp.path(), &["api", "worker"]);

    let refused = fun_in(
        tmp.path(),
        &["run", "jobs:lapse_hold", "--subject", "hold/1"],
    );

    let said = said(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("CLI_110"), "{said}");
    assert!(said.contains("api, worker"), "{said}");
    assert!(said.contains("--app <name>"), "{said}");
}

#[test]
fn a_name_in_a_namespace_no_app_serves_is_an_unknown_command() {
    let tmp = TempDir::new().expect("a temporary directory");
    project(tmp.path(), &["worker"]);

    let refused = fun_in(tmp.path(), &["run", "inbox:parked"]);

    let said = said(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("CLI_035"), "{said}");
}
