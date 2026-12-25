//! An app that migrates YSQL alone links no CQL code and no TypeDB code, one that migrates
//! TypeDB alone links neither table engine, and `rustls-pemfile` is linked only through
//! TypeDB.
//!
//! Asked of cargo's own resolution: the umbrella's feature forwarding decides it.

use std::path::Path;
use std::process::Command;

/// The workspace root this crate sits in.
fn workspace() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/database_migrator is two levels below the workspace root")
}

/// The crates `fundamental` links as a normal dependency with exactly `features`.
fn linked_by(features: &str) -> String {
    let output = Command::new(env!("CARGO"))
        .current_dir(workspace())
        .args([
            "tree",
            "--offline",
            "--package",
            "fundamental",
            "--no-default-features",
            "--features",
            features,
            "--edges",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .output()
        .expect("cargo runs");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn the_migrator_with_ysql_alone_links_no_cql_crate() {
    let linked = linked_by("migrator,sql");
    assert!(linked.contains("fundamental_db_migrator"), "{linked}");
    assert!(linked.contains("fundamental_sql"), "{linked}");
    for absent in [
        "fundamental_cql",
        "scylla",
        "rustls-pemfile",
        "fundamental_typeql",
        "typedb-driver",
    ] {
        assert!(
            !linked.lines().any(|line| line.starts_with(absent)),
            "a YSQL-only migrator links {absent}"
        );
    }
}

#[test]
fn the_migrator_with_ycql_links_the_cql_crate() {
    let linked = linked_by("migrator,cql");
    assert!(
        linked
            .lines()
            .any(|line| line.starts_with("fundamental_cql")),
        "{linked}"
    );
    assert!(
        !linked
            .lines()
            .any(|line| line.starts_with("fundamental_sql ")),
        "{linked}"
    );
    for absent in ["fundamental_typeql", "typedb-driver"] {
        assert!(
            !linked.lines().any(|line| line.starts_with(absent)),
            "a YCQL-only migrator links {absent}"
        );
    }
}

#[test]
fn the_migrator_with_typedb_alone_links_the_typeql_crate_and_no_table_engine() {
    let linked = linked_by("migrator,typeql");
    for present in [
        "fundamental_db_migrator",
        "fundamental_typeql",
        "typedb-driver",
    ] {
        assert!(
            linked.lines().any(|line| line.starts_with(present)),
            "a TypeDB migrator links {present}: {linked}"
        );
    }
    for absent in [
        "fundamental_sql ",
        "fundamental_cql",
        "fundamental_offline",
        "scylla",
        "sqlx",
    ] {
        assert!(
            !linked.lines().any(|line| line.starts_with(absent)),
            "a TypeDB-only migrator links {absent}"
        );
    }
}

#[test]
fn no_build_without_the_typeql_feature_links_the_typedb_driver() {
    let linked = linked_by("migrator,sql,cql,offline");
    for absent in ["fundamental_typeql", "typedb-driver"] {
        assert!(
            !linked.lines().any(|line| line.starts_with(absent)),
            "a migrator of every table engine links {absent}"
        );
    }
}

/// Every crate of the workspace's widest build that links `rustls-pemfile`, each line its
/// depth below `rustls-pemfile` and then the crate, dependents under what they depend on.
fn dependents_of_rustls_pemfile() -> String {
    let output = Command::new(env!("CARGO"))
        .current_dir(workspace())
        .args([
            "tree",
            "--offline",
            "--workspace",
            "--all-features",
            "--edges",
            "normal",
            "--invert",
            "rustls-pemfile",
            "--prefix",
            "depth",
            "--format",
            "{p}",
        ])
        .output()
        .expect("cargo runs");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Whether a line of cargo's tree names TypeDB's driver or a crate of TypeDB's engine.
fn is_typedb(krate: &str) -> bool {
    krate.starts_with("typedb-driver ") || krate.contains("(https://github.com/typedb/typedb")
}

/// The crates that link `rustls-pemfile` with no TypeDB crate between them and it, and the
/// crates that link it through one.
fn before_and_after_typedb(tree: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    // The depth of the TypeDB crate the lines below it are dependents of.
    let mut typedb_at: Option<usize> = None;
    for line in tree.lines() {
        let digits = line.chars().take_while(char::is_ascii_digit).count();
        let Ok(depth) = line[..digits].parse::<usize>() else {
            continue;
        };
        let krate = line[digits..].trim_end_matches(" (*)");
        if typedb_at.is_some_and(|at| depth <= at) {
            typedb_at = None;
        }
        if typedb_at.is_some() {
            after.push(krate);
        } else if is_typedb(krate) {
            typedb_at = Some(depth);
        } else if depth > 0 {
            before.push(krate);
        }
    }
    (before, after)
}

#[test]
fn rustls_pemfile_is_linked_only_through_typedb() {
    const WHY: &str = "rustls-pemfile is unmaintained (RUSTSEC-2025-0134) and is tolerated only \
                       where TypeDB's driver or engine brings it; parse PEM with rustls-pki-types";
    let tree = dependents_of_rustls_pemfile();
    let (before, after) = before_and_after_typedb(&tree);
    assert!(
        !after.is_empty(),
        "nothing links rustls-pemfile through TypeDB any more: forbid it outright again\n{tree}"
    );
    for krate in before {
        // A crate of this workspace is a path, and one cargo shows on both sides of TypeDB
        // has its dependents listed on one side only.
        assert!(
            !krate.contains("(/") && !after.contains(&krate),
            "{krate} links rustls-pemfile without TypeDB between them. {WHY}\n{tree}"
        );
    }

    let linked = linked_by("migrator,sql,cql,offline");
    assert!(
        !linked
            .lines()
            .any(|line| line.starts_with("rustls-pemfile")),
        "a build without the typeql feature links rustls-pemfile. {WHY}"
    );
}
