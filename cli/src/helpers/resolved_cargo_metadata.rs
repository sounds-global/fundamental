//! [`resolved_cargo_metadata`]: the workspace as cargo lists it, with its dependency graph.

use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::helpers::MetadataFailure;
use crate::helpers::read_metadata::read_metadata;

/// The answer of `cargo metadata --format-version 1` for the workspace at `root`, with the
/// resolved dependency graph.
///
/// # Errors
/// [`MetadataFailure`] when cargo cannot start, exits non-zero or answers something that is not
/// JSON.
pub(crate) fn resolved_cargo_metadata(root: &Path) -> Result<Value, MetadataFailure> {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args(["metadata", "--format-version", "1"]);
    read_metadata(&mut command, root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_without_a_workspace_exits_non_zero_with_cargos_reason() {
        let empty = tempfile::tempdir().expect("a directory");
        let failure = resolved_cargo_metadata(empty.path()).expect_err("no manifest, no answer");
        assert!(
            matches!(&failure, MetadataFailure::Exited { stderr, .. } if !stderr.is_empty()),
            "{failure:?}"
        );
    }

    #[test]
    fn a_good_answer_carries_the_resolved_graph() {
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
        let metadata = resolved_cargo_metadata(root).expect("cargo answers");
        assert!(
            metadata["resolve"]["nodes"].is_array(),
            "a dependency graph"
        );
    }
}
