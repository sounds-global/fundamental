//! `fun add app` and `fun add surface native` against a file already where their crate goes:
//! each is refused as `CLI_105` before anything is written, as `fun new` is.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

mod common;
use common::fun_in;

/// The worker project `acme`, its app `main` beside the domain `shared`.
fn worker_acme() -> (TempDir, PathBuf) {
    let tmp = TempDir::new().expect("a temporary directory");
    let root = tmp.path().join("acme");
    let out = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .args(["new", "acme"])
        .arg(&root)
        .args(["--domain", "shared", "--surfaces", "worker"])
        .output()
        .expect("spawn fun");
    assert!(out.status.success(), "`fun new` failed: {out:?}");
    (tmp, root)
}

/// Every file under `dir` but `.git`, by its path relative to `dir`, with its text, sorted.
fn tree(dir: &Path) -> Vec<(PathBuf, String)> {
    fn walk(root: &Path, dir: &Path, files: &mut Vec<(PathBuf, String)>) {
        for entry in fs::read_dir(dir).expect("read a directory").flatten() {
            let path = entry.path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, files);
            } else {
                let relative = path.strip_prefix(root).expect("under the root").to_owned();
                let bytes = fs::read(&path).expect("read a file");
                files.push((relative, String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files);
    files.sort();
    files
}

/// A refused run: the project before it, the file in the way, and the run's output.
struct Refused {
    _tmp: TempDir,
    root: PathBuf,
    in_the_way: PathBuf,
    before: Vec<(PathBuf, String)>,
    out: Output,
}

impl Refused {
    /// `fun <args>` in the worker project `acme`, with the developer's own file at `file`.
    fn run(file: &str, args: &[&str]) -> Self {
        let (tmp, root) = worker_acme();
        let in_the_way = root.join(file);
        fs::create_dir_all(in_the_way.parent().expect("a parent")).expect("create its directory");
        fs::write(&in_the_way, "# mine\n").expect("write the developer's file");
        let before = tree(&root);
        let out = fun_in(&root, args);
        Self {
            _tmp: tmp,
            root,
            in_the_way,
            before,
            out,
        }
    }

    /// `fun add app billing` with a file already at `apps/billing/Cargo.toml`.
    fn add_app() -> Self {
        Self::run(
            "apps/billing/Cargo.toml",
            &["add", "app", "billing", "--surfaces", "worker", "--yes"],
        )
    }

    /// `fun add surface native` with a file already at `apps/main/native/Cargo.toml`.
    fn add_native() -> Self {
        Self::run("apps/main/native/Cargo.toml", &["add", "surface", "native"])
    }

    fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.out.stderr).into_owned()
    }

    fn stdout(&self) -> String {
        String::from_utf8_lossy(&self.out.stdout).into_owned()
    }

    fn assert_cli_105_naming_the_file(&self) {
        assert!(!self.out.status.success(), "{:?}", self.out);
        let stderr = self.stderr();
        assert!(stderr.contains("error[CLI_105]:"), "{stderr}");
        let named = format!(
            "{} already exists; a scaffold never overwrites a file. Move it aside and run it again",
            self.in_the_way.display()
        );
        assert!(stderr.contains(&named), "{stderr}");
    }

    fn assert_nothing_changed(&self) {
        assert_eq!(tree(&self.root), self.before);
    }
}

#[test]
fn an_app_over_an_existing_file_fails_as_cli_105_naming_it() {
    Refused::add_app().assert_cli_105_naming_the_file();
}

#[test]
fn an_app_over_an_existing_file_is_refused_before_the_review() {
    let refused = Refused::add_app();
    assert!(!refused.stdout().contains("Review"), "{}", refused.stdout());
    assert!(!refused.stderr().contains("Review"), "{}", refused.stderr());
}

#[test]
fn an_app_over_an_existing_file_changes_nothing() {
    Refused::add_app().assert_nothing_changed();
}

#[test]
fn a_native_surface_over_an_existing_file_fails_as_cli_105_naming_it() {
    Refused::add_native().assert_cli_105_naming_the_file();
}

#[test]
fn a_native_surface_over_an_existing_file_changes_nothing() {
    Refused::add_native().assert_nothing_changed();
}
