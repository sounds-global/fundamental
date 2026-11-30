//! The [`ensure_re_exported_module()`] helper, which ensures a child module's `mod` and its
//! `pub use <name>::*;` together.

use std::path::Path;

use tracing::{debug, instrument};

use crate::CliError;
use crate::helpers::{ModuleCheck, ModuleSource, glob_of};

/// Ensure the Rust source at `path` declares the child module `module` and re-exports it whole,
/// as `mod <module>;` and `pub use <module>::*;`, appending whichever is missing (or creating
/// the file). `true` when a line was added, `false` when the file already has both.
///
/// The file is read and parsed once. The module counts as declared by any top-level
/// `mod <module>`, decided by the same function
/// [`ensure_module_decl`](fn@crate::helpers::ensure_module_decl) uses, and as re-exported by any
/// top-level public `use` item that is a glob of it, as [`glob_of()`] decides, so
/// `pub use hello :: *; // greeting` counts, while a glob inside an inline `mod` or a comment
/// does not. A file that does not parse (which is logged as a warning with its error) counts
/// only the two whole lines.
///
/// # Errors
/// [`CliError::FileIo`] if the file cannot be read or written.
#[instrument(skip_all, fields(path = %path.display(), module), err(Debug))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn ensure_re_exported_module(path: &Path, module: &str) -> Result<bool, CliError> {
    let mod_line = format!("mod {module};");
    let glob_line = format!("pub use {module}::*;");
    let source = ModuleSource::read(path)?;
    let (check, declared, re_exported) = match source.parsed() {
        Some(file) => (
            ModuleCheck::ItemScan,
            ModuleSource::declares_module(&file, module),
            file.items
                .iter()
                .any(|item| glob_of(item).is_some_and(|globbed| globbed == module)),
        ),
        None => (
            ModuleCheck::WholeLine,
            source.has_line(&mod_line),
            source.has_line(&glob_line),
        ),
    };
    let missing: Vec<&str> = [(!declared, &mod_line), (!re_exported, &glob_line)]
        .into_iter()
        .filter_map(|(missing, line)| missing.then_some(line.as_str()))
        .collect();
    let added = !missing.is_empty();
    if added {
        source.append(&missing.join("\n"))?;
    }
    debug!(
        module,
        check = check.as_str(),
        added_mod = !declared,
        added_glob = !re_exported,
        "ensured re-exported module"
    );
    Ok(added)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::helpers::logged;
    use tempfile::TempDir;

    /// A module file with an unclosed brace, which `syn` cannot parse.
    const UNPARSED: &str = "pub mod hello;\nfn broken() {\n";

    /// Writes `before` to a fresh `mod.rs`, or leaves none when it is `None`, ensures `hello` is
    /// declared and re-exported in it, and returns whether lines were added and the file
    /// afterwards.
    fn re_exported(before: Option<&str>) -> (bool, String) {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("events").join("mod.rs");
        if let Some(before) = before {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, before).unwrap();
        }
        let added = ensure_re_exported_module(&path, "hello").unwrap();
        (added, fs::read_to_string(&path).unwrap())
    }

    #[test]
    fn a_missing_module_file_gets_the_module_and_its_glob() {
        assert_eq!(
            re_exported(None),
            (true, "mod hello;\npub use hello::*;\n".to_owned())
        );
    }

    #[test]
    fn an_empty_module_file_gets_the_module_and_its_glob() {
        assert_eq!(
            re_exported(Some("")),
            (true, "mod hello;\npub use hello::*;\n".to_owned())
        );
    }

    #[test]
    fn a_module_file_with_both_is_left_and_nothing_is_added() {
        let before = "//! Events.\nmod hello;\npub use hello::*;\n";
        assert_eq!(re_exported(Some(before)), (false, before.to_owned()));
    }

    #[test]
    fn a_module_file_with_only_the_module_gets_the_glob() {
        let before = "//! Events.\npub mod hello;\n";
        assert_eq!(
            re_exported(Some(before)),
            (true, format!("{before}pub use hello::*;\n"))
        );
    }

    #[test]
    fn a_module_file_with_only_the_glob_gets_the_module() {
        let before = "//! Events.\npub use hello::*;\n";
        assert_eq!(
            re_exported(Some(before)),
            (true, format!("{before}mod hello;\n"))
        );
    }

    #[test]
    fn a_glob_with_a_trailing_comment_counts_as_the_re_export() {
        let before = "mod hello;\npub use hello::*; // greeting\n";
        assert_eq!(re_exported(Some(before)), (false, before.to_owned()));
    }

    #[test]
    fn a_glob_spaced_otherwise_counts_as_the_re_export() {
        let before = "mod hello;\npub use hello :: *;\n";
        assert_eq!(re_exported(Some(before)), (false, before.to_owned()));
    }

    #[test]
    fn a_named_re_export_is_not_the_glob() {
        let before = "mod hello;\npub use hello::Hello;\n";
        assert_eq!(
            re_exported(Some(before)),
            (true, format!("{before}pub use hello::*;\n"))
        );
    }

    #[test]
    fn a_glob_that_is_not_public_is_not_the_re_export() {
        let before = "mod hello;\nuse hello::*;\n";
        assert_eq!(
            re_exported(Some(before)),
            (true, format!("{before}pub use hello::*;\n"))
        );
    }

    #[test]
    fn a_glob_of_another_module_is_not_the_re_export() {
        let before = "mod hello;\npub use hellos::*;\n";
        assert_eq!(
            re_exported(Some(before)),
            (true, format!("{before}pub use hello::*;\n"))
        );
    }

    #[test]
    fn a_glob_inside_an_inline_module_is_not_the_top_level_re_export() {
        let before = "mod hello;\nmod inner {\n    pub use hello::*;\n}\n";
        assert_eq!(
            re_exported(Some(before)),
            (true, format!("{before}pub use hello::*;\n"))
        );
    }

    #[test]
    fn a_glob_inside_a_block_comment_is_not_the_re_export() {
        let before = "mod hello;\n/*\npub use hello::*;\n*/\n";
        assert_eq!(
            re_exported(Some(before)),
            (true, format!("{before}pub use hello::*;\n"))
        );
    }

    #[test]
    fn a_module_declared_in_another_form_counts_for_the_re_exported_module() {
        let before = "#[cfg(feature = \"events\")]\npub(crate) mod hello;\npub use hello::*;\n";
        assert_eq!(re_exported(Some(before)), (false, before.to_owned()));
    }

    #[test]
    fn a_module_file_that_does_not_parse_falls_back_to_whole_lines() {
        let before = "pub use hello :: *;\nfn broken() {\n";
        assert_eq!(
            re_exported(Some(before)),
            (true, format!("{before}mod hello;\npub use hello::*;\n"))
        );
    }

    #[test]
    fn a_module_file_that_does_not_parse_keeps_the_whole_lines_it_has() {
        let before = "mod hello;\npub use hello::*;\nfn broken() {\n";
        assert_eq!(re_exported(Some(before)), (false, before.to_owned()));
    }

    #[test]
    fn a_module_file_that_does_not_parse_is_a_warning_with_its_error() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, UNPARSED).unwrap();
        let (result, logs) = logged(|| ensure_re_exported_module(&path, "hello"));
        result.unwrap();
        assert!(
            logs.contains("WARN")
                && logs.contains("does not parse; falling back to the whole-line check")
                && logs.contains("error=")
                && logs.contains("check=\"whole line\""),
            "{logs}"
        );
    }

    #[test]
    fn the_check_and_what_was_added_are_logged_in_the_span() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, "pub mod hello;\n").unwrap();
        let (result, logs) = logged(|| ensure_re_exported_module(&path, "hello"));
        assert!(result.unwrap());
        assert!(
            logs.contains("ensure_re_exported_module")
                && logs.contains("module=\"hello\"")
                && logs.contains("ensured re-exported module")
                && logs.contains("check=\"item scan\"")
                && logs.contains("added_mod=false")
                && logs.contains("added_glob=true"),
            "{logs}"
        );
    }

    #[test]
    fn a_failure_to_write_the_module_file_is_logged_with_its_error() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("events"), "a file, not a directory").unwrap();
        let path = tmp.path().join("events").join("mod.rs");
        let (result, logs) = logged(|| ensure_re_exported_module(&path, "hello"));
        assert!(matches!(result, Err(CliError::FileIo { .. })), "{result:?}");
        assert!(logs.contains("error=") && logs.contains("Io"), "{logs}");
    }
}
