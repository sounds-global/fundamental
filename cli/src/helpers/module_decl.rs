//! The [`ensure_module_decl`] helper, which appends a `mod` declaration, bare or behind a
//! `cfg(feature)` gate, to a `.rs` file, and [`ensure_re_exported_module`], which ensures a
//! child module's `mod` and its `pub use <name>::*;` together.

use std::fs;
use std::path::Path;

use syn::{File, Ident, Item, ItemMod, parse_file, parse_str};
use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::{create_parent_dirs, glob_of, read_if_present};

/// Ensure the Rust source at `path` declares `decl`, appending it (or creating the file);
/// behind `#[cfg(feature = "<gate>")]` when `gate` names one. `true` when the lines were added,
/// `false` when the file already declares it. A `[vis] mod <name>;` line is already declared by
/// any top-level `mod <name>`, whatever its visibility, attributes or `cfg` gate; any other line,
/// such as a `pub use`, only by the whole line, as is every line of a file that does not parse.
///
/// # Errors
/// [`CliError::FileIo`] if the file cannot be read or written.
#[instrument(skip_all, fields(path = %path.display(), gate, decl), err(Debug))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn ensure_module_decl(
    path: &Path,
    gate: Option<&str>,
    decl: &str,
) -> Result<bool, CliError> {
    match gate {
        Some(gate) => ensure_lines(path, decl, &format!("#[cfg(feature = \"{gate}\")]\n{decl}")),
        None => ensure_lines(path, decl, decl),
    }
}

/// Ensure the Rust source at `path` declares the child module `module` and re-exports it whole,
/// as `mod <module>;` and `pub use <module>::*;`, appending whichever is missing (or creating
/// the file). `true` when a line was added, `false` when the file already has both.
///
/// The file is read and parsed once. The module counts as declared by any top-level
/// `mod <module>`, decided by the same function [`ensure_module_decl`] uses, and as
/// re-exported by any top-level public `use` item that is a glob of it, as [`glob_of`] decides,
/// so `pub use hello :: *; // greeting` counts, while a glob inside an inline `mod` or a
/// comment does not. A file that does not parse (which is logged as a warning with its error)
/// counts only the two whole lines.
///
/// # Errors
/// [`CliError::FileIo`] if the file cannot be read or written.
#[instrument(skip_all, fields(path = %path.display(), module), err(Debug))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn ensure_re_exported_module(path: &Path, module: &str) -> Result<bool, CliError> {
    let mod_line = format!("mod {module};");
    let glob_line = format!("pub use {module}::*;");
    let existing = read_or_empty(path)?;
    let (check, declared, re_exported) = match parsed(&existing) {
        Some(file) => (
            Check::ItemScan,
            declares_module(&file, module),
            file.items
                .iter()
                .any(|item| glob_of(item).is_some_and(|globbed| globbed == module)),
        ),
        None => (
            Check::WholeLine,
            has_line(&existing, &mod_line),
            has_line(&existing, &glob_line),
        ),
    };
    let missing: Vec<&str> = [(!declared, &mod_line), (!re_exported, &glob_line)]
        .into_iter()
        .filter_map(|(missing, line)| missing.then_some(line.as_str()))
        .collect();
    let added = !missing.is_empty();
    if added {
        append(path, existing, &missing.join("\n"))?;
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

/// Append `lines` to the file at `path` unless it already declares `decl`, as [`declares`]
/// decides; `true` when they were appended. Which check decided, and whether the lines were
/// added, is logged inside the caller's span.
///
/// # Errors
/// [`CliError::FileIo`] if the file cannot be read or written.
fn ensure_lines(path: &Path, decl: &str, lines: &str) -> Result<bool, CliError> {
    let existing = read_or_empty(path)?;
    let (check, declared) = declares(&existing, decl);
    let added = !declared;
    if added {
        append(path, existing, lines)?;
    }
    debug!(
        decl,
        check = check.as_str(),
        added,
        "ensured module declaration"
    );
    Ok(added)
}

/// How [`declares`] decided that a source declares a line.
#[derive(Debug, Clone, Copy)]
enum Check {
    /// A top-level `mod` item of the declared name, in whatever form.
    ItemScan,
    /// The whole line, trimmed.
    WholeLine,
}

impl Check {
    /// The name the log records the check under.
    const fn as_str(self) -> &'static str {
        match self {
            Self::ItemScan => "item scan",
            Self::WholeLine => "whole line",
        }
    }
}

/// Whether `source` already declares `decl`, and which check decided. When `decl` is a
/// `[vis] mod <name>;` line, any top-level `mod <name>` counts, whatever its visibility,
/// attributes or `cfg` gate, inline or not. Any other line, such as a `pub use`, or a source
/// that does not parse (which is logged as a warning with its error), counts only as the whole
/// line.
fn declares(source: &str, decl: &str) -> (Check, bool) {
    let Some(name) = declared_module(decl) else {
        return (Check::WholeLine, has_line(source, decl));
    };
    match parsed(source) {
        Some(file) => (Check::ItemScan, declares_module(&file, &name.to_string())),
        None => (Check::WholeLine, has_line(source, decl)),
    }
}

/// Whether `file` has a top-level `mod <name>`, whatever its visibility, attributes or `cfg`
/// gate, inline or not. The one decision both [`declares`] and [`ensure_re_exported_module`]
/// make about a module.
fn declares_module(file: &File, name: &str) -> bool {
    file.items
        .iter()
        .any(|item| matches!(item, Item::Mod(module) if module.ident == name))
}

/// `source` parsed as a Rust file, or `None` when it does not parse, which is logged as a
/// warning with its error inside the caller's span, since the caller then falls back to
/// [`has_line`].
fn parsed(source: &str) -> Option<File> {
    parse_file(source)
        .inspect_err(|e| {
            warn!(
                error = %e,
                "the module file does not parse; falling back to the whole-line check"
            );
        })
        .ok()
}

/// Whether some line of `source`, trimmed, is exactly `wanted`: the check for a line that is not
/// a module declaration, and for every line of a file that does not parse.
fn has_line(source: &str, wanted: &str) -> bool {
    source.lines().any(|line| line.trim() == wanted)
}

/// The module name `decl` declares when it is a bare `[vis] mod <name>;` line, with no
/// attributes and no body.
fn declared_module(decl: &str) -> Option<Ident> {
    parse_str::<ItemMod>(decl)
        .ok()
        .filter(|module| module.attrs.is_empty() && module.content.is_none())
        .map(|module| module.ident)
}

/// The text at `path`, or empty when there is no file yet (which is logged).
///
/// # Errors
/// [`CliError::FileIo`] when the file exists but cannot be read.
fn read_or_empty(path: &Path) -> Result<String, CliError> {
    Ok(read_if_present(path)?.unwrap_or_else(|| {
        debug!(path = %path.display(), "no file yet; starting from empty");
        String::new()
    }))
}

/// Write `existing` with `lines` appended on a line of their own to `path`, creating its parent.
///
/// # Errors
/// [`CliError::FileIo`] when the parent directory cannot be created or the file cannot be written.
fn append(path: &Path, mut existing: String, lines: &str) -> Result<(), CliError> {
    create_parent_dirs(path)?;
    if !existing.is_empty() && !existing.ends_with('\n') {
        existing.push('\n');
    }
    existing.push_str(lines);
    existing.push('\n');
    fs::write(path, existing).map_err(|e| CliError::file_io(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::logged;
    use tempfile::TempDir;

    #[test]
    fn a_parent_that_is_a_file_is_a_file_io_error_naming_it() {
        use crate::helpers::assert_file_io;
        let tmp = TempDir::new().unwrap();
        let blocker = tmp.path().join("src");
        fs::write(&blocker, "a file where the directory goes\n").unwrap();

        let err = append(&blocker.join("lib.rs"), String::new(), "mod post;")
            .expect_err("the parent is a file");

        assert_file_io(&err, &blocker);
    }

    #[test]
    fn appends_to_an_existing_file() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        fs::write(&path, "//! crate\n\npub struct A;\n").unwrap();
        ensure_module_decl(&path, None, "pub mod models;").unwrap();
        let out = fs::read_to_string(&path).unwrap();
        assert!(out.contains("pub struct A;"), "{out}");
        assert!(out.contains("pub mod models;"), "{out}");
    }

    #[test]
    fn is_idempotent() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        ensure_module_decl(&path, None, "pub mod post;").unwrap();
        ensure_module_decl(&path, None, "pub mod post;").unwrap();
        let out = fs::read_to_string(&path).unwrap();
        assert_eq!(out.matches("pub mod post;").count(), 1, "{out}");
    }

    #[test]
    fn says_whether_it_added_the_declaration() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        assert!(ensure_module_decl(&path, None, "pub mod post;").unwrap());
        assert!(!ensure_module_decl(&path, None, "pub mod post;").unwrap());
    }

    #[test]
    fn creates_the_file_when_missing() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("models").join("mod.rs");
        ensure_module_decl(&path, None, "pub mod post;").unwrap();
        assert!(path.exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), "pub mod post;\n");
    }

    #[test]
    fn a_substring_match_does_not_suppress_the_append() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, "pub mod posts;\n").unwrap();
        ensure_module_decl(&path, None, "pub mod post;").unwrap();
        let out = fs::read_to_string(&path).unwrap();
        assert!(out.contains("pub mod posts;"), "{out}");
        assert!(out.contains("pub mod post;"), "{out}");
    }

    #[test]
    fn a_missing_file_is_logged_as_starting_from_empty() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        let (result, logs) = logged(|| ensure_module_decl(&path, None, "pub mod post;"));
        result.unwrap();
        assert!(logs.contains("no file yet; starting from empty"), "{logs}");
    }

    #[test]
    fn gated_logs_that_it_added_the_declaration() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        let (result, logs) = logged(|| ensure_module_decl(&path, Some("sync"), "pub mod slices;"));
        result.unwrap();
        assert!(
            logs.contains("ensured module declaration") && logs.contains("added=true"),
            "{logs}"
        );
    }

    #[test]
    fn gated_appends_the_gate_and_the_declaration() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        fs::write(&path, "pub mod models;").unwrap();
        let added = ensure_module_decl(&path, Some("sync"), "pub mod slices;").unwrap();
        assert!(added);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "pub mod models;\n#[cfg(feature = \"sync\")]\npub mod slices;\n"
        );
    }

    #[test]
    fn gated_leaves_an_existing_declaration_unchanged() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        let root = "#[cfg(feature = \"sync\")]\npub mod slices;\n";
        fs::write(&path, root).unwrap();
        let added = ensure_module_decl(&path, Some("sync"), "pub mod slices;").unwrap();
        assert!(!added);
        assert_eq!(fs::read_to_string(&path).unwrap(), root);
    }

    #[test]
    fn gated_logs_that_an_existing_declaration_was_left() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        fs::write(&path, "pub mod slices;\n").unwrap();
        let (result, logs) = logged(|| ensure_module_decl(&path, Some("sync"), "pub mod slices;"));
        result.unwrap();
        assert!(
            logs.contains("ensured module declaration") && logs.contains("added=false"),
            "{logs}"
        );
    }

    #[test]
    fn gated_creates_the_file_when_missing() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("src").join("lib.rs");
        let added = ensure_module_decl(&path, Some("sync"), "pub mod slices;").unwrap();
        assert!(added);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "#[cfg(feature = \"sync\")]\npub mod slices;\n"
        );
    }

    #[test]
    fn gated_does_not_count_a_substring_as_a_match() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        fs::write(&path, "pub mod slices_old;\n").unwrap();
        let added = ensure_module_decl(&path, Some("sync"), "pub mod slices;").unwrap();
        assert!(added);
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("\npub mod slices;\n")
        );
    }

    /// Writes `before` to a fresh `mod.rs`, ensures `decl` in it, and returns whether it was
    /// added and the file afterwards.
    fn ensured(before: &str, decl: &str) -> (bool, String) {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, before).unwrap();
        let added = ensure_module_decl(&path, None, decl).unwrap();
        (added, fs::read_to_string(&path).unwrap())
    }

    #[test]
    fn a_public_module_counts_as_declared() {
        let before = "//! Events.\npub mod hello;\n";
        assert_eq!(ensured(before, "mod hello;"), (false, before.to_owned()));
    }

    #[test]
    fn a_crate_visible_module_counts_as_declared() {
        let before = "//! Events.\npub(crate) mod hello;\n";
        assert_eq!(ensured(before, "mod hello;"), (false, before.to_owned()));
    }

    #[test]
    fn a_module_behind_an_attribute_counts_as_declared() {
        let before = "//! Events.\n#[path = \"greeting.rs\"] mod hello;\n";
        assert_eq!(ensured(before, "mod hello;"), (false, before.to_owned()));
    }

    #[test]
    fn a_module_behind_a_feature_gate_counts_as_declared() {
        let before = "//! Events.\n#[cfg(feature = \"events\")]\npub mod hello;\n";
        assert_eq!(ensured(before, "mod hello;"), (false, before.to_owned()));
    }

    #[test]
    fn a_private_module_counts_as_declared_for_a_public_declaration() {
        let before = "//! Models.\nmod post;\n";
        assert_eq!(ensured(before, "pub mod post;"), (false, before.to_owned()));
    }

    #[test]
    fn an_inline_module_counts_as_declared() {
        let before = "//! Events.\nmod hello {\n    pub struct Hello;\n}\n";
        assert_eq!(ensured(before, "mod hello;"), (false, before.to_owned()));
    }

    #[test]
    fn a_module_whose_name_only_starts_with_the_name_is_not_a_declaration() {
        let (added, after) = ensured("//! Events.\npub mod hellos;\n", "mod hello;");
        assert_eq!(
            (added, after.as_str()),
            (true, "//! Events.\npub mod hellos;\nmod hello;\n")
        );
    }

    #[test]
    fn a_nested_module_is_not_a_top_level_declaration() {
        let before = "mod inner {\n    mod hello;\n}\n";
        assert_eq!(
            ensured(before, "mod hello;"),
            (true, format!("{before}mod hello;\n"))
        );
    }

    #[test]
    fn a_re_export_is_matched_as_the_whole_line() {
        let before = "mod hello;\npub use hello::Hello;\n";
        assert_eq!(
            ensured(before, "pub use hello::*;"),
            (true, format!("{before}pub use hello::*;\n"))
        );
    }

    #[test]
    fn a_re_export_already_there_is_left() {
        let before = "mod hello;\npub use hello::*;\n";
        assert_eq!(
            ensured(before, "pub use hello::*;"),
            (false, before.to_owned())
        );
    }

    #[test]
    fn a_re_export_is_logged_as_decided_by_the_whole_line() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, "pub use hello::*;\n").unwrap();
        let (result, logs) = logged(|| ensure_module_decl(&path, None, "pub use hello::*;"));
        assert!(!result.unwrap());
        assert!(
            logs.contains("ensured module declaration")
                && logs.contains("check=\"whole line\"")
                && logs.contains("added=false"),
            "{logs}"
        );
    }

    /// A module file with an unclosed brace, which `syn` cannot parse.
    const UNPARSED: &str = "pub mod hello;\nfn broken() {\n";

    #[test]
    fn a_file_that_does_not_parse_falls_back_to_the_whole_line() {
        assert_eq!(
            ensured(UNPARSED, "mod hello;"),
            (true, format!("{UNPARSED}mod hello;\n"))
        );
    }

    #[test]
    fn a_file_that_does_not_parse_still_finds_the_whole_line() {
        let before = "mod hello;\nfn broken() {\n";
        assert_eq!(ensured(before, "mod hello;"), (false, before.to_owned()));
    }

    #[test]
    fn a_file_that_does_not_parse_is_a_warning_with_its_error() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, UNPARSED).unwrap();
        let (result, logs) = logged(|| ensure_module_decl(&path, None, "mod hello;"));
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
    fn a_module_declared_in_another_form_is_logged_as_found_by_the_item_scan() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, "pub mod hello;\n").unwrap();
        let (result, logs) = logged(|| ensure_module_decl(&path, None, "mod hello;"));
        assert!(!result.unwrap());
        assert!(
            logs.contains("ensured module declaration")
                && logs.contains("check=\"item scan\"")
                && logs.contains("added=false"),
            "{logs}"
        );
    }

    #[test]
    fn a_failure_is_logged_with_its_error() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("models"), "a file, not a directory").unwrap();
        let path = tmp.path().join("models").join("mod.rs");
        let (result, logs) = logged(|| ensure_module_decl(&path, None, "pub mod post;"));
        assert!(matches!(result, Err(CliError::FileIo { .. })), "{result:?}");
        assert!(logs.contains("error=") && logs.contains("Io"), "{logs}");
    }

    #[test]
    fn gated_a_failure_is_logged_with_its_error() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("src"), "a file, not a directory").unwrap();
        let path = tmp.path().join("src").join("lib.rs");
        let (result, logs) = logged(|| ensure_module_decl(&path, Some("sync"), "pub mod slices;"));
        assert!(matches!(result, Err(CliError::FileIo { .. })), "{result:?}");
        assert!(logs.contains("error=") && logs.contains("Io"), "{logs}");
    }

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
