//! [`ModuleSource`]: a Rust module file read once, which the module-declaration helpers check
//! and append to.

use std::fs;
use std::path::Path;

use syn::{File, Item, parse_file};
use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::{create_parent_dirs, read_if_present};

/// The text of the Rust source at `path`, read once and empty when there is no file yet, which
/// answers whether it declares a module or holds a line and appends lines to it.
///
/// It is shared by [`ensure_module_decl`](fn@crate::helpers::ensure_module_decl) and
/// [`ensure_re_exported_module`](fn@crate::helpers::ensure_re_exported_module), so both read,
/// parse, check and write a module file the same way.
#[derive(Debug)]
pub(crate) struct ModuleSource<'p> {
    /// Where the source lives, and where [`ModuleSource::append`] writes it.
    path: &'p Path,
    /// The source text, empty when there is no file yet.
    text: String,
}

impl<'p> ModuleSource<'p> {
    /// The source at `path`, or an empty one when there is no file yet (which is logged). Its
    /// span carries the path; an error is logged once, by the calling helper's span.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the file exists but cannot be read.
    #[instrument(level = "debug", skip_all, fields(path = %path.display()))]
    pub(crate) fn read(path: &'p Path) -> Result<Self, CliError> {
        let text = read_if_present(path)?.unwrap_or_else(|| {
            debug!(path = %path.display(), "no file yet; starting from empty");
            String::new()
        });
        Ok(Self { path, text })
    }

    /// The source parsed as a Rust file, or `None` when it does not parse, which is logged as a
    /// warning with its error inside the caller's span, since the caller then falls back to
    /// [`ModuleSource::has_line`].
    pub(crate) fn parsed(&self) -> Option<File> {
        parse_file(&self.text)
            .inspect_err(|e| {
                warn!(
                    error = %e,
                    "the module file does not parse; falling back to the whole-line check"
                );
            })
            .ok()
    }

    /// Whether some line of the source, trimmed, is exactly `wanted`: the check for a line that
    /// is not a module declaration, and for every line of a file that does not parse.
    pub(crate) fn has_line(&self, wanted: &str) -> bool {
        self.text.lines().any(|line| line.trim() == wanted)
    }

    /// Whether `file` has a top-level `mod <name>`, whatever its visibility, attributes or `cfg`
    /// gate, inline or not. The one decision every module-declaration helper makes about a
    /// module.
    pub(crate) fn declares_module(file: &File, name: &str) -> bool {
        file.items
            .iter()
            .any(|item| matches!(item, Item::Mod(module) if module.ident == name))
    }

    /// Write the source with `lines` appended on a line of their own, creating the file's
    /// parent directory. Its span carries the path; an error is logged once, by the calling
    /// helper's span.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the parent directory cannot be created or the file cannot be
    /// written.
    #[instrument(level = "debug", skip_all, fields(path = %self.path.display()))]
    pub(crate) fn append(self, lines: &str) -> Result<(), CliError> {
        let Self { path, mut text } = self;
        create_parent_dirs(path)?;
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(lines);
        text.push('\n');
        fs::write(path, text).map_err(|e| CliError::file_io(path, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::logged;
    use tempfile::TempDir;

    /// A source holding `text`, as if read from `path`.
    fn source<'p>(path: &'p Path, text: &str) -> ModuleSource<'p> {
        ModuleSource {
            path,
            text: text.to_owned(),
        }
    }

    #[test]
    fn reading_an_existing_file_holds_its_text() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, "mod hello;\n").unwrap();
        let read = ModuleSource::read(&path).unwrap();
        assert!(read.has_line("mod hello;"), "{read:?}");
    }

    #[test]
    fn reading_a_missing_file_starts_from_empty_and_logs_it() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        let (read, logs) = logged(|| ModuleSource::read(&path));
        assert_eq!(read.unwrap().text, "");
        assert!(
            logs.contains("no file yet; starting from empty") && logs.contains("read"),
            "{logs}"
        );
    }

    #[test]
    fn reading_a_directory_is_a_file_io_error_naming_it() {
        use crate::helpers::assert_file_io;
        let tmp = TempDir::new().unwrap();
        let err = ModuleSource::read(tmp.path()).expect_err("a directory is not a file");
        assert_file_io(&err, tmp.path());
    }

    #[test]
    fn source_that_parses_is_a_file() {
        let path = Path::new("mod.rs");
        assert!(source(path, "mod hello;\n").parsed().is_some());
    }

    #[test]
    fn source_that_does_not_parse_is_none_and_a_warning_with_its_error() {
        let path = Path::new("mod.rs");
        let unparsed = source(path, "fn broken() {\n");
        let (parsed, logs) = logged(|| unparsed.parsed());
        assert!(parsed.is_none());
        assert!(
            logs.contains("WARN")
                && logs.contains("does not parse; falling back to the whole-line check")
                && logs.contains("error="),
            "{logs}"
        );
    }

    #[test]
    fn a_line_with_surrounding_whitespace_is_the_line() {
        let path = Path::new("mod.rs");
        assert!(source(path, "  mod hello;  \n").has_line("mod hello;"));
    }

    #[test]
    fn a_line_that_only_contains_the_wanted_text_is_not_the_line() {
        let path = Path::new("mod.rs");
        assert!(!source(path, "mod hellos;\n").has_line("mod hello;"));
    }

    #[test]
    fn an_empty_source_has_no_line() {
        let path = Path::new("mod.rs");
        assert!(!source(path, "").has_line("mod hello;"));
    }

    #[test]
    fn a_top_level_module_of_the_name_is_declared() {
        let file = parse_file("#[cfg(test)]\npub(crate) mod hello;\n").unwrap();
        assert!(ModuleSource::declares_module(&file, "hello"));
    }

    #[test]
    fn a_module_of_another_name_is_not_declared() {
        let file = parse_file("mod hellos;\n").unwrap();
        assert!(!ModuleSource::declares_module(&file, "hello"));
    }

    #[test]
    fn a_nested_module_is_not_declared_at_the_top_level() {
        let file = parse_file("mod inner {\n    mod hello;\n}\n").unwrap();
        assert!(!ModuleSource::declares_module(&file, "hello"));
    }

    #[test]
    fn appending_to_text_without_a_final_newline_starts_a_line_of_its_own() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        source(&path, "mod a;").append("mod b;").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "mod a;\nmod b;\n");
    }

    #[test]
    fn appending_to_an_empty_source_creates_the_file_and_its_parent() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("events").join("mod.rs");
        source(&path, "").append("mod b;").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "mod b;\n");
    }

    #[test]
    fn a_parent_that_is_a_file_is_a_file_io_error_naming_it() {
        use crate::helpers::assert_file_io;
        let tmp = TempDir::new().unwrap();
        let blocker = tmp.path().join("src");
        fs::write(&blocker, "a file where the directory goes\n").unwrap();
        let path = blocker.join("lib.rs");
        let source = ModuleSource {
            path: &path,
            text: String::new(),
        };

        let err = source
            .append("mod post;")
            .expect_err("the parent is a file");

        assert_file_io(&err, &blocker);
    }
}
