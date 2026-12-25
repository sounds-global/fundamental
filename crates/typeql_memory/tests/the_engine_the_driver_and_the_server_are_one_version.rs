//! The engine in this crate, the driver and the container image the tests start are one
//! version of TypeDB.
//!
//! The memory backend is trusted because it runs the code the server runs. That holds only
//! while the three are bumped together, so this fails when one moves alone.

use std::fs::read_to_string;
use std::path::{Path, PathBuf};

use fundamental_typeql_memory::ENGINE_VERSION;

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/typeql_memory is two levels below the workspace root")
        .to_path_buf()
}

fn text(path: &str) -> String {
    let path = workspace().join(path);
    read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// What follows `before` on each line of `text` that has it, up to the next `"`.
fn quoted_after<'t>(text: &'t str, before: &str) -> Vec<&'t str> {
    text.lines()
        .filter_map(|line| line.split_once(before))
        .filter_map(|(_, after)| after.split('"').next())
        .collect()
}

/// The version `Cargo.lock` resolves the registry package `name` to.
fn locked(lock: &str, name: &str) -> Vec<String> {
    lock.split("[[package]]")
        .filter(|package| package.contains(&format!("name = \"{name}\"\n")))
        .flat_map(|package| quoted_after(package, "version = \""))
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_engine_is_built_from_the_tag_of_its_version() {
    let manifest = text("crates/typeql_memory/Cargo.toml");
    let tags = quoted_after(&manifest, "tag = \"");

    assert!(
        tags.len() > 10,
        "the engine's crates are git tags: {tags:?}"
    );
    for tag in tags {
        assert_eq!(
            tag, ENGINE_VERSION,
            "an engine crate is not from the tag ENGINE_VERSION names"
        );
    }
}

#[test]
fn the_locked_engine_the_driver_and_the_parser_are_the_engines_version() {
    let lock = text("Cargo.lock");

    assert_eq!(
        locked(&lock, "typedb-driver"),
        [ENGINE_VERSION],
        "the driver the container tests speak with is another version than the engine: bump \
         `typedb-driver`, the engine's tags and the image together"
    );
    let sources = quoted_after(&lock, "source = \"git+https://github.com/typedb/");
    assert!(!sources.is_empty(), "the engine is locked from git");
    for source in sources {
        assert!(
            source.contains(&format!("?tag={ENGINE_VERSION}#")),
            "an engine crate is locked from `{source}`, not from the tag {ENGINE_VERSION}"
        );
    }
    let root = text("Cargo.toml");
    assert_eq!(
        quoted_after(&root, "typedb-driver = \"="),
        [ENGINE_VERSION],
        "the workspace pins the driver exactly"
    );
    assert_eq!(
        quoted_after(&root, "typeql = \"="),
        [ENGINE_VERSION],
        "the workspace pins the parser exactly"
    );
}

#[test]
fn the_container_the_parity_tests_start_is_the_engines_version() {
    let server = text("crates/test_containers/src/typeql/typedb_server.rs");

    assert_eq!(
        quoted_after(&server, "const IMAGE: &str = \""),
        ["typedb/typedb"]
    );
    assert_eq!(
        quoted_after(&server, "const TAG: &str = \""),
        [ENGINE_VERSION],
        "the image the container tests start is another version than the engine: the parity \
         suites would compare two versions of TypeDB"
    );
}
