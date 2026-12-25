//! Every build without TypeDB compiles one TLS provider into rustls, aws-lc-rs, and in a build
//! with TypeDB nothing but TypeDB compiles ring in beside it.
//!
//! With two providers compiled in, a `rustls::ClientConfig::builder()` that names neither
//! panics unless one was installed for the process. TypeDB's driver cannot be built without
//! ring, so `fundamental_typeql::install_tls_provider` installs aws-lc-rs wherever TypeDB
//! starts being used; nothing else is given that allowance. Cargo's own resolution is asked,
//! so a feature a dependency turns on three crates away is seen.

use std::fs::read_to_string;
use std::path::Path;
use std::process::Command;

/// The rustls every crate of the workspace links, as cargo names a package.
const RUSTLS: &str = "rustls@0.23";

/// What to do about a second provider.
const ONE_PROVIDER: &str = "aws-lc-rs is the one TLS provider: turn the dependency's ring \
                            feature off, or its aws-lc-rs one on";

fn workspace() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/<name> sits two levels under the workspace root")
}

/// What links `package` over `edges` in the build `scope` selects, each line its depth below
/// `package` and then the crate or the feature, dependents under what they depend on. Cargo
/// lists the dependents of a line once, and marks its later repeats `(*)`.
fn inverted(scope: &[&str], package: &str, edges: &str) -> String {
    let output = Command::new(env!("CARGO"))
        .current_dir(workspace())
        .args(["tree", "--offline"])
        .args(scope)
        .args([
            "--edges", edges, "--invert", package, "--prefix", "depth", "--format", "{p}",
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

/// What links `package` in the workspace's widest build, tests included: what a crate's tests
/// link is unified with what the crate links.
fn dependents_of(package: &str, edges: &str) -> String {
    inverted(&["--workspace", "--all-features"], package, edges)
}

/// A line of cargo's tree as its depth and what it names, without the repeat mark.
fn depth_and_name(line: &str) -> Option<(usize, &str)> {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let depth = line[..digits].parse().ok()?;
    Some((depth, line[digits..].trim_end_matches(" (*)")))
}

/// What `node` is listed over in `tree`: the lines one level below its first, whole, listing.
fn dependents_under<'a>(tree: &'a str, node: &str) -> Vec<&'a str> {
    let mut lines = tree
        .lines()
        .filter_map(depth_and_name)
        .skip_while(|(_, name)| *name != node);
    let Some((at, _)) = lines.next() else {
        return Vec::new();
    };
    lines
        .take_while(|(depth, _)| *depth > at)
        .filter(|(depth, _)| *depth == at + 1)
        .map(|(_, name)| name)
        .collect()
}

/// Whether a line of cargo's tree names TypeDB's driver or a crate of TypeDB's engine.
fn is_typedb(krate: &str) -> bool {
    krate.starts_with("typedb-driver ") || krate.contains("(https://github.com/typedb/typedb")
}

/// The crates that link the root of `tree` with no TypeDB crate between them and it, and the
/// crates that link it through one.
fn before_and_after_typedb(tree: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    // The depth of the TypeDB crate the lines below it are dependents of.
    let mut typedb_at: Option<usize> = None;
    for (depth, krate) in tree.lines().filter_map(depth_and_name) {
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

/// The umbrella crate's features, each with the features and dependencies it turns on.
fn umbrella_features() -> Vec<(String, Vec<String>)> {
    let manifest = read_to_string(workspace().join("Cargo.toml")).expect("the root manifest");
    let (_, table) = manifest
        .split_once("\n[features]\n")
        .expect("the umbrella crate declares features");
    let table = table.split("\n[").next().unwrap_or(table);
    let mut features: Vec<(String, Vec<String>)> = Vec::new();
    for line in table.lines().filter(|line| !line.starts_with('#')) {
        let (name, turned_on) = match line.split_once(" = ") {
            Some((name, turned_on)) if !name.starts_with([' ', '"']) => (Some(name), turned_on),
            _ => (None, line),
        };
        if let Some(name) = name {
            features.push((name.to_owned(), Vec::new()));
        }
        if let Some((_, items)) = features.last_mut() {
            items.extend(turned_on.split('"').skip(1).step_by(2).map(str::to_owned));
        }
    }
    features
}

/// The umbrella crate's features that turn no TypeDB feature on, directly or through another.
fn features_without_typedb() -> Vec<String> {
    let features = umbrella_features();
    let mut with_typedb: Vec<&str> = features
        .iter()
        .map(|(name, _)| name.as_str())
        .filter(|name| name.starts_with("typeql"))
        .collect();
    loop {
        let reached = with_typedb.len();
        for (name, items) in &features {
            let turns_typedb_on = items
                .iter()
                .any(|item| with_typedb.contains(&item.as_str()));
            if turns_typedb_on && !with_typedb.contains(&name.as_str()) {
                with_typedb.push(name);
            }
        }
        if with_typedb.len() == reached {
            break;
        }
    }
    features
        .iter()
        .map(|(name, _)| name.clone())
        .filter(|name| !with_typedb.contains(&name.as_str()))
        .collect()
}

#[test]
fn the_features_without_typedb_are_read_from_the_manifest() {
    let without = features_without_typedb();
    for feature in ["std", "sql", "cql", "nats", "ws_client", "native", "app"] {
        assert!(without.iter().any(|name| name == feature), "{without:?}");
    }
    for feature in ["typeql", "typeql-test-support", "typeql-memory", "full"] {
        assert!(!without.iter().any(|name| name == feature), "{without:?}");
    }
}

#[test]
fn every_build_without_typedb_compiles_aws_lc_rs_alone_into_rustls() {
    let features = features_without_typedb().join(",");
    let scope = [
        "--package",
        "fundamental",
        "--no-default-features",
        "--features",
        &features,
    ];
    let tree = inverted(&scope, RUSTLS, "features,normal");
    assert!(
        tree.contains("rustls feature \"aws-lc-rs\""),
        "a build of every feature but TypeDB's compiles no aws-lc-rs into rustls\n{tree}"
    );
    let ring = dependents_under(&tree, "rustls feature \"ring\"");
    assert!(
        !tree.contains("rustls feature \"ring\""),
        "a build without the typeql feature compiles ring into rustls, through {ring:?}: a \
         `rustls::ClientConfig::builder()` that names no provider panics in it. {ONE_PROVIDER}"
    );
}

#[test]
fn ring_is_compiled_into_rustls_only_through_typedb() {
    let tree = dependents_of(RUSTLS, "features,normal,dev");
    let ring = dependents_under(&tree, "rustls feature \"ring\"");
    assert!(
        !ring.is_empty(),
        "nothing compiles ring into rustls any more: hold one provider outright again, here \
         and in crates/native/tests/aws_lc_rs_is_the_tls_provider.rs\n{tree}"
    );
    // TypeDB's driver and engine speak gRPC through tonic 0.12, whose rustls is ring's, and
    // the engine reports through sentry over ureq 2, whose rustls is ring's as well.
    let mut through = Vec::new();
    for enabler in ring {
        if enabler == "tokio-rustls feature \"ring\"" {
            through.extend(dependents_under(&tree, enabler));
        } else {
            through.push(enabler);
        }
    }
    for enabler in through {
        let package = ["tonic v0.12.", "ureq v2."]
            .iter()
            .find(|known| enabler.starts_with(**known))
            .map(|known| known.trim_end_matches('.').replace(" v", "@"));
        let Some(package) = package else {
            panic!("{enabler} compiles ring into rustls. {ONE_PROVIDER}\n{tree}");
        };
        let dependents = dependents_of(&package, "normal,dev");
        let (before, after) = before_and_after_typedb(&dependents);
        assert!(
            !after.is_empty(),
            "nothing links {package} through TypeDB\n{dependents}"
        );
        for krate in before {
            // A crate of this workspace is a path, and one cargo shows on both sides of
            // TypeDB has its dependents listed on one side only.
            assert!(
                !krate.contains("(/") && !after.contains(&krate),
                "{krate} links {package}, which compiles ring into rustls, without TypeDB \
                 between them. {ONE_PROVIDER}\n{dependents}"
            );
        }
    }
}
