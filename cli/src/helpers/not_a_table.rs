//! [`not_a_table`]: the refusal of a manifest entry that is not a table.

use std::path::Path;

use crate::CliError;

/// The refusal of a manifest at `path` whose `what` entry is not a table.
pub(crate) fn not_a_table(what: &str, path: &Path) -> CliError {
    CliError::TomlParse {
        path: path.display().to_string(),
        reason: format!("`{what}` is not a table"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::assert_not_a_table;

    #[test]
    fn the_refusal_names_the_entry_and_the_manifest() {
        let error = not_a_table("workspace", Path::new("Cargo.toml"));
        assert_not_a_table(&error, "`workspace` is not a table");
        assert!(
            matches!(&error, CliError::TomlParse { path, .. } if path == "Cargo.toml"),
            "{error:?}"
        );
    }
}
