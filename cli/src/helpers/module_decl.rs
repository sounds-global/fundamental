//! The [`ensure_module_decl`] helper, which appends a `mod` declaration or a line such as a
//! `pub use`, bare or behind a `cfg(feature)` gate, to a `.rs` file.

use std::path::Path;

use syn::{Item, parse_str};
use tracing::{debug, instrument};

use crate::CliError;
use crate::helpers::{ModuleCheck, ModuleSource, glob_of};

/// Ensure the Rust source at `path` declares `decl`, appending it (or creating the file);
/// behind `#[cfg(feature = "<gate>")]` when `gate` names one. `true` when the lines were added,
/// `false` when the file already declares it. A `[vis] mod <name>;` line is already declared by
/// any top-level `mod <name>`, whatever its visibility, attributes or `cfg` gate; a
/// `pub use <name>::*;` line by any top-level public glob `use` of `<name>`, however it is spaced
/// or commented, as [`glob_of()`](fn@crate::helpers::glob_of) decides; any other line only by the
/// whole line, as is every line of a file that does not parse.
///
/// # Errors
/// [`CliError::FileIo`] if the file cannot be read or written.
#[instrument(skip_all, fields(path = %path.display(), gate, decl))]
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

/// Append `lines` to the file at `path` unless it already declares `decl`, as [`declares`]
/// decides; `true` when they were appended. Which check decided, and whether the lines were
/// added, is logged inside its span, which carries the path and the declaration.
///
/// # Errors
/// [`CliError::FileIo`] if the file cannot be read or written; the dispatch in `Cli::run` logs it.
#[instrument(level = "debug", skip(path, lines), fields(path = %path.display()))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn ensure_lines(path: &Path, decl: &str, lines: &str) -> Result<bool, CliError> {
    let source = ModuleSource::read(path)?;
    let (check, declared) = declares(&source, decl);
    let added = !declared;
    if added {
        source.append(lines)?;
    }
    debug!(
        decl,
        check = check.as_str(),
        added,
        "ensured module declaration"
    );
    Ok(added)
}

/// Whether `source` already declares `decl`, and which check decided. When `decl` is a
/// `[vis] mod <name>;` line, any top-level `mod <name>` counts, whatever its visibility,
/// attributes or `cfg` gate, inline or not; when it is a `pub use <name>::*;` line, any top-level
/// public glob `use` of `<name>` counts. Any other line, or a source that does not parse (which
/// is logged as a warning with its error), counts only as the whole line.
fn declares(source: &ModuleSource<'_>, decl: &str) -> (ModuleCheck, bool) {
    let Some(question) = DeclQuestion::of(decl) else {
        return (ModuleCheck::WholeLine, source.has_line(decl));
    };
    let scan = source.scan();
    let declared = match &question {
        DeclQuestion::Module(name) => scan.declares_module(name, decl),
        DeclQuestion::Glob(name) => scan.re_exports(name, decl),
    };
    (scan.check(), declared)
}

/// What a declaration line asks of a module file that the item scan can answer: whether it
/// declares a module, or re-exports one whole. A line that asks neither is checked as a whole
/// line.
enum DeclQuestion {
    /// A bare `[vis] mod <name>;` line, with no attributes and no body.
    Module(String),
    /// A `pub use <name>::*;` line, as [`glob_of()`] reads it.
    Glob(String),
}

impl DeclQuestion {
    /// The question `decl` asks, or `None` when it does not parse or asks neither.
    fn of(decl: &str) -> Option<Self> {
        let item = parse_str::<Item>(decl).ok()?;
        match &item {
            Item::Mod(module) if module.attrs.is_empty() && module.content.is_none() => {
                Some(Self::Module(module.ident.to_string()))
            }
            _ => glob_of(&item).map(Self::Glob),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::helpers::{assert_span, logged};
    use tempfile::TempDir;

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
    fn a_glob_re_export_spaced_otherwise_counts_as_declared() {
        let before = "mod hello;\npub use hello :: *;\n";
        assert_eq!(
            ensured(before, "pub use hello::*;"),
            (false, before.to_owned())
        );
    }

    #[test]
    fn a_glob_re_export_with_a_trailing_comment_counts_as_declared() {
        let before = "mod hello;\npub use hello::*; // hello\n";
        assert_eq!(
            ensured(before, "pub use hello::*;"),
            (false, before.to_owned())
        );
    }

    #[test]
    fn a_named_re_export_is_not_the_glob() {
        let before = "mod hello;\npub use hello::Hello;\n";
        assert_eq!(
            ensured(before, "pub use hello::*;"),
            (true, format!("{before}pub use hello::*;\n"))
        );
    }

    #[test]
    fn a_glob_of_another_module_is_not_the_re_export() {
        let before = "pub use hellos::*;\n";
        assert_eq!(
            ensured(before, "pub use hello::*;"),
            (true, format!("{before}pub use hello::*;\n"))
        );
    }

    #[test]
    fn a_glob_inside_an_inline_module_is_not_a_top_level_re_export() {
        let before = "mod inner {\n    pub use hello::*;\n}\n";
        assert_eq!(
            ensured(before, "pub use hello::*;"),
            (true, format!("{before}pub use hello::*;\n"))
        );
    }

    #[test]
    fn a_file_that_does_not_parse_counts_a_glob_re_export_only_as_the_whole_line() {
        let before = "pub use hello :: *;\nfn broken() {\n";
        assert_eq!(
            ensured(before, "pub use hello::*;"),
            (true, format!("{before}pub use hello::*;\n"))
        );
    }

    #[test]
    fn a_file_that_does_not_parse_is_a_warning_for_a_glob_re_export() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, "pub use hello::*;\nfn broken() {\n").unwrap();
        let (result, logs) = logged(|| ensure_module_decl(&path, None, "pub use hello::*;"));
        assert!(!result.unwrap());
        assert!(
            logs.contains("WARN")
                && logs.contains("does not parse; falling back to the whole-line check")
                && logs.contains("error=")
                && logs.contains("check=\"whole line\""),
            "{logs}"
        );
    }

    #[test]
    fn a_line_that_is_neither_a_module_nor_a_glob_is_logged_as_decided_by_the_whole_line() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        let line = "fundamental::messages::messages!();";
        fs::write(&path, format!("{line}\n")).unwrap();
        let (result, logs) = logged(|| ensure_module_decl(&path, None, line));
        assert!(!result.unwrap());
        assert!(
            logs.contains("check=\"whole line\"") && logs.contains("added=false"),
            "{logs}"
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
    fn a_re_export_is_logged_as_decided_by_the_item_scan() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, "pub use hello::*;\n").unwrap();
        let (result, logs) = logged(|| ensure_module_decl(&path, None, "pub use hello::*;"));
        assert!(!result.unwrap());
        assert!(
            logs.contains("ensured module declaration")
                && logs.contains("check=\"item scan\"")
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
    fn a_failure_is_left_to_the_command_to_log_under_its_path() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("models"), "a file, not a directory").unwrap();
        let path = tmp.path().join("models").join("mod.rs");
        let (result, logs) = logged(|| ensure_module_decl(&path, None, "pub mod post;"));
        assert!(matches!(result, Err(CliError::FileIo { .. })), "{result:?}");
        assert!(logs.contains(&format!("path={}", path.display())), "{logs}");
        assert!(!logs.contains("ERROR"), "{logs}");
    }

    #[test]
    fn gated_a_failure_is_left_to_the_command_to_log_under_its_path() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("src"), "a file, not a directory").unwrap();
        let path = tmp.path().join("src").join("lib.rs");
        let (result, logs) = logged(|| ensure_module_decl(&path, Some("sync"), "pub mod slices;"));
        assert!(matches!(result, Err(CliError::FileIo { .. })), "{result:?}");
        assert!(logs.contains(&format!("path={}", path.display())), "{logs}");
        assert!(!logs.contains("ERROR"), "{logs}");
    }

    #[test]
    fn ensuring_the_lines_opens_a_debug_span_naming_the_path_and_the_declaration() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        let (added, logs) = logged(|| ensure_lines(&path, "pub mod slices;", "pub mod slices;"));
        assert!(added.unwrap());
        let opened = logs
            .lines()
            .find(|line| line.contains("ensure_lines{"))
            .unwrap_or_else(|| panic!("no ensure_lines span: {logs}"));
        assert!(opened.contains("DEBUG"), "{logs}");
        assert_span(
            opened,
            "ensure_lines",
            &[
                ("path", &path.display().to_string()),
                ("decl", "\"pub mod slices;\""),
            ],
        );
    }
}
