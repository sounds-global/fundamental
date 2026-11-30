//! [`ModuleSource`]: a Rust module file read once, which the module-declaration helpers check
//! and append to, and [`ModuleCheck`], which says how they decided.

use std::fs;
use std::path::Path;

use syn::{File, Item, parse_file};
use tracing::{debug, warn};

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
    /// The source at `path`, or an empty one when there is no file yet (which is logged).
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the file exists but cannot be read.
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
    /// parent directory.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the parent directory cannot be created or the file cannot be
    /// written.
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

/// How a module-declaration helper decided whether a [`ModuleSource`] declares a line.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ModuleCheck {
    /// A top-level item of the declared name, in whatever form.
    ItemScan,
    /// The whole line, trimmed.
    WholeLine,
}

impl ModuleCheck {
    /// The name the log records the check under.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::ItemScan => "item scan",
            Self::WholeLine => "whole line",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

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
