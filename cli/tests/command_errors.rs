//! A failed `fun` command is logged once, by the dispatch, even when it fails inside another
//! command it runs: `fun package` inside the build, `fun migrate verify` inside the spawn.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

mod common;
use common::fun_in;

/// A committed project whose `fun.toml` is `manifest`, with `files` beside it.
fn committed_project(manifest: &str, files: &[(&str, &str)]) -> TempDir {
    let tmp = TempDir::new().expect("tempdir");
    fs::write(tmp.path().join("fun.toml"), manifest).expect("fun.toml");
    for (path, text) in files {
        let path = tmp.path().join(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("its directory");
        fs::write(path, text).expect("a file");
    }
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "."],
        &["commit", "-q", "-m", "first"],
    ] {
        git(tmp.path(), args);
    }
    tmp
}

fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(root)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

/// The error events `fun` logged on stderr; its own `error[CLI_…]` line is not one.
fn error_events(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter(|line| line.contains(" ERROR "))
        .map(str::to_owned)
        .collect()
}

/// A worker app `main` whose root `Cargo.toml` cargo cannot parse, so `cargo build` fails before
/// anything compiles.
fn unbuildable_project() -> TempDir {
    committed_project(
        "[project]\nname = \"p\"\n\n[apps.main]\nworker = {}\n",
        &[("Cargo.toml", "this is not [ a manifest\n")],
    )
}

/// An app `ops` whose crate declares no `migrate` binary.
fn project_without_a_migrator() -> TempDir {
    committed_project(
        "[project]\nname = \"p\"\n",
        &[("apps/ops/Cargo.toml", "[package]\nname = \"ops\"\n")],
    )
}

#[test]
fn a_package_that_fails_in_its_build_is_logged_once() {
    let project = unbuildable_project();

    let output = fun_in(project.path(), &["package", "main"]);

    assert!(!output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[CLI_026]:"), "{stderr}");
    let errors = error_events(&output);
    assert_eq!(errors.len(), 1, "{stderr}");
    assert!(errors[0].contains("code=\"CLI_026\""), "{stderr}");
    assert!(errors[0].contains("BuildFailed"), "{stderr}");
}

#[test]
fn a_package_builds_inside_the_build_span_naming_its_app_profile_and_surface() {
    let project = unbuildable_project();

    let output = fun_in(project.path(), &["--verbose", "package", "main"]);

    let stderr = String::from_utf8_lossy(&output.stderr);
    let build = ":run{app=Some(\"main\") release=true surface=Some(Web)}:";
    assert!(
        stderr
            .lines()
            .any(|line| line.contains(" DEBUG ") && line.contains(build)),
        "{stderr}"
    );
    assert!(
        error_events(&output)
            .iter()
            .all(|line| !line.contains(build)),
        "the build span logs no error of its own: {stderr}"
    );
}

#[test]
fn a_migration_verify_that_fails_in_its_spawn_is_logged_once() {
    let project = project_without_a_migrator();

    let output = fun_in(
        project.path(),
        &["migrate", "verify", "--app", "ops", "--base", "main"],
    );

    assert!(!output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[CLI_041]:"), "{stderr}");
    let errors = error_events(&output);
    assert_eq!(errors.len(), 1, "{stderr}");
    assert!(errors[0].contains("code=\"CLI_041\""), "{stderr}");
    assert!(errors[0].contains("AppBinMissing"), "{stderr}");
}

#[test]
fn a_migration_verify_spawns_inside_the_spawn_span_naming_its_app_bin_and_words() {
    let project = project_without_a_migrator();

    let output = fun_in(
        project.path(),
        &[
            "--verbose",
            "migrate",
            "verify",
            "--app",
            "ops",
            "--base",
            "main",
        ],
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    let spawn = ":run{app=Some(\"ops\") bin=None words=[\"verify\", ";
    assert!(
        stderr
            .lines()
            .any(|line| line.contains(" DEBUG ") && line.contains(spawn)),
        "{stderr}"
    );
    assert!(
        error_events(&output)
            .iter()
            .all(|line| !line.contains(spawn)),
        "the spawn span logs no error of its own: {stderr}"
    );
}
