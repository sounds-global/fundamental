//! [`single_domain_project`]: a project in the layout older projects have.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use super::rewrite;

/// The name of the project [`single_domain_project`] makes, and of the domain it starts with.
#[allow(dead_code)]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "readability baseline"
)]
pub const SINGLE: &str = "app";

/// A project as `fun new` wrote it before `domain/<name>/`: the worker app `main` beside one
/// domain crate directly at `domain/`.
///
/// # Panics
/// If `fun new` cannot be run or fails, or the project cannot be rewritten.
#[allow(dead_code)]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "readability baseline"
)]
pub fn single_domain_project() -> (TempDir, PathBuf) {
    let tmp = TempDir::new().expect("a temporary directory");
    let root = tmp.path().join(SINGLE);
    let status = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .args(["new", SINGLE])
        .arg(&root)
        .args(["--surfaces", "worker"])
        .status()
        .expect("spawn fun");
    assert!(status.success(), "`fun new` exited non-zero: {status:?}");
    into_single_domain_layout(&root, SINGLE);
    (tmp, root)
}

/// Rewrites the freshly generated project at `root` into the single layout older projects have:
/// the domain crate `domain/<name>/` moved to `domain/` as the package `domain`, which each app
/// depends on by path under that fixed name, with no workspace dependency.
fn into_single_domain_layout(root: &Path, name: &str) {
    let package = format!("domain_{name}");

    let moved = root.join("domain_moving");
    fs::rename(root.join("domain").join(name), &moved).expect("move the domain crate out");
    fs::remove_dir(root.join("domain")).expect("remove the emptied domain directory");
    fs::rename(&moved, root.join("domain")).expect("move the domain crate to domain/");
    rewrite(&root.join("domain/Cargo.toml"), |text| {
        text.replacen(&format!("name = \"{package}\""), "name = \"domain\"", 1)
    });

    rewrite(&root.join("Cargo.toml"), |text| {
        text.replace(&format!("\"domain/{name}\""), "\"domain\"")
            .lines()
            .filter(|line| {
                !line.starts_with(&format!("{package} = "))
                    && !line.starts_with("# The project's domain crates")
            })
            .map(|line| format!("{line}\n"))
            .collect()
    });

    // Each app crate, and the islands crate one level below it.
    let members: Vec<(PathBuf, &str)> = fs::read_dir(root.join("apps"))
        .map(|apps| apps.flatten().map(|app| app.path()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .flat_map(|app| [(app.join("islands"), "../../.."), (app, "../..")])
        .filter(|(member, _)| member.join("Cargo.toml").is_file())
        .collect();
    for (member, up) in members {
        rewrite(&member.join("Cargo.toml"), |text| {
            text.replace(
                &format!("{package} = {{ workspace = true"),
                &format!("domain = {{ path = \"{up}/domain\""),
            )
            .replace(&format!("\"{package}/"), "\"domain/")
        });
        let lib = member.join("src/lib.rs");
        if lib.is_file() {
            rewrite(&lib, |text| {
                text.replace(&format!("use {package} as _;"), "use domain as _;")
            });
        }
    }
}
