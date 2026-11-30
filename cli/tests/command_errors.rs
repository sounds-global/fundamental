//! A failed `fun` command is logged once, by the dispatch, even when it fails inside another
//! command it runs: `fun package` inside the build, `fun migrate verify` inside the spawn.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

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

fn fun_in(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fun"))
        .args(args)
        // Offline: a `fun` verb that ends in cargo must never reach the network.
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("RUST_LOG")
        .current_dir(root)
        .output()
        .expect("spawn fun")
}

/// The error events `fun` logged on stderr; its own `error[CLI_…]` line is not one.
fn error_events(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter(|line| line.contains(" ERROR "))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_package_that_fails_in_its_build_is_logged_once() {
    // A root `Cargo.toml` cargo cannot parse fails `cargo build` before anything compiles.
    let project = committed_project(
        "[project]\nname = \"p\"\n\n[apps.main]\nworker = {}\n",
        &[("Cargo.toml", "this is not [ a manifest\n")],
    );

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
fn a_migration_verify_that_fails_in_its_spawn_is_logged_once() {
    let project = committed_project(
        "[project]\nname = \"p\"\n",
        &[("apps/ops/Cargo.toml", "[package]\nname = \"ops\"\n")],
    );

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
