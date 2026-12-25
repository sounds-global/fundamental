//! `fundamental_typeql` reads zone names and zoned local times with the `chrono-tz` version
//! TypeDB itself builds with, so that a constraint value it takes or refuses is one the server
//! takes or refuses.
//!
//! Asked of cargo's own resolution: a TypeDB upgrade that moves its `chrono-tz` fails here
//! until the pin in `crates/typeql/Cargo.toml` moves with it.

use std::process::Command;

/// What `cargo tree` prints, a package per line, for `args`.
fn tree(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["tree", "--offline", "--edges", "normal", "--prefix", "none"])
        .args(["--format", "{p}"])
        .args(args)
        .output()
        .expect("cargo runs");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The `chrono-tz` version `fundamental_typeql` depends on directly.
fn pinned() -> String {
    let direct = tree(&["--package", "fundamental_typeql", "--depth", "1"]);
    let versions: Vec<&str> = direct
        .lines()
        .filter_map(|line| line.strip_prefix("chrono-tz v"))
        .map(|rest| rest.split(' ').next().unwrap_or(rest))
        .collect();
    assert_eq!(versions.len(), 1, "one direct chrono-tz: {direct}");
    versions[0].to_owned()
}

#[test]
fn the_adapter_reads_zones_with_the_chrono_tz_the_engine_builds_with() {
    let version = pinned();
    let spec = format!("chrono-tz@{version}");
    let dependents = tree(&["--package", "fundamental_typeql_memory", "--invert", &spec]);

    let of_typedb = dependents
        .lines()
        .any(|line| !line.starts_with("chrono-tz ") && !line.starts_with("fundamental"));
    assert!(
        of_typedb,
        "no TypeDB crate builds with chrono-tz {version}, the version fundamental_typeql \
         pins: move the pin in crates/typeql/Cargo.toml to TypeDB's\n{dependents}"
    );
}
