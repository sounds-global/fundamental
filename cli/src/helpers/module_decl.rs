//! The [`ensure_module_decl`] and [`ensure_gated_module_decl`] helpers: append a `mod`
//! declaration, bare or behind a `cfg(feature)` gate, to a `.rs` file.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use tracing::{debug, instrument};

use crate::CliError;

/// Ensure the Rust source at `path` has the whole line `decl`, appending it (or creating the
/// file); `true` when the line was added, `false` when it was already there.
///
/// # Errors
/// [`CliError::Io`] if the file cannot be read or written.
#[instrument(skip_all, fields(path = %path.display(), decl), err(Debug))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn ensure_module_decl(path: &Path, decl: &str) -> Result<bool, CliError> {
    ensure_lines(path, decl, decl)
}

/// Ensure the Rust source at `path` declares `decl`, appending it behind
/// `#[cfg(feature = "<gate>")]` (or creating the file); `true` when the lines were added, `false`
/// when the whole line `decl` was already there, gated or not.
///
/// # Errors
/// [`CliError::Io`] if the file cannot be read or written.
#[instrument(skip_all, fields(path = %path.display(), gate, decl), err(Debug))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn ensure_gated_module_decl(
    path: &Path,
    gate: &str,
    decl: &str,
) -> Result<bool, CliError> {
    ensure_lines(path, decl, &format!("#[cfg(feature = \"{gate}\")]\n{decl}"))
}

/// Append `lines` to the file at `path` unless it already holds the whole line `decl`; `true`
/// when they were appended. Which branch was taken is logged, inside the caller's span.
///
/// # Errors
/// [`CliError::Io`] if the file cannot be read or written.
fn ensure_lines(path: &Path, decl: &str, lines: &str) -> Result<bool, CliError> {
    let existing = read_or_empty(path)?;
    let added = !existing.lines().any(|line| line.trim() == decl);
    if added {
        append(path, existing, lines)?;
    }
    debug!(decl, added, "ensured module declaration");
    Ok(added)
}

/// The text at `path`, or empty when there is no file yet (which is logged).
///
/// # Errors
/// [`CliError::Io`] when the file exists but cannot be read.
fn read_or_empty(path: &Path) -> Result<String, CliError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            debug!(path = %path.display(), "no file yet; starting from empty");
            Ok(String::new())
        }
        Err(e) => Err(CliError::Io {
            path: path.display().to_string(),
            reason: e.to_string(),
        }),
    }
}

/// Write `existing` with `lines` appended on a line of their own to `path`, creating its parent.
///
/// # Errors
/// [`CliError::Io`] when the parent directory cannot be created or the file cannot be written.
fn append(path: &Path, mut existing: String, lines: &str) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| CliError::Io {
            path: parent.display().to_string(),
            reason: e.to_string(),
        })?;
    }
    if !existing.is_empty() && !existing.ends_with('\n') {
        existing.push('\n');
    }
    existing.push_str(lines);
    existing.push('\n');
    fs::write(path, existing).map_err(|e| CliError::Io {
        path: path.display().to_string(),
        reason: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::logged;
    use tempfile::TempDir;

    #[test]
    fn appends_to_an_existing_file() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        fs::write(&path, "//! crate\n\npub struct A;\n").unwrap();
        ensure_module_decl(&path, "pub mod models;").unwrap();
        let out = fs::read_to_string(&path).unwrap();
        assert!(out.contains("pub struct A;"), "{out}");
        assert!(out.contains("pub mod models;"), "{out}");
    }

    #[test]
    fn is_idempotent() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        ensure_module_decl(&path, "pub mod post;").unwrap();
        ensure_module_decl(&path, "pub mod post;").unwrap();
        let out = fs::read_to_string(&path).unwrap();
        assert_eq!(out.matches("pub mod post;").count(), 1, "{out}");
    }

    #[test]
    fn says_whether_it_added_the_declaration() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        assert!(ensure_module_decl(&path, "pub mod post;").unwrap());
        assert!(!ensure_module_decl(&path, "pub mod post;").unwrap());
    }

    #[test]
    fn creates_the_file_when_missing() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("models").join("mod.rs");
        ensure_module_decl(&path, "pub mod post;").unwrap();
        assert!(path.exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), "pub mod post;\n");
    }

    #[test]
    fn a_substring_match_does_not_suppress_the_append() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, "pub mod posts;\n").unwrap();
        ensure_module_decl(&path, "pub mod post;").unwrap();
        let out = fs::read_to_string(&path).unwrap();
        assert!(out.contains("pub mod posts;"), "{out}");
        assert!(out.contains("pub mod post;"), "{out}");
    }

    #[test]
    fn a_missing_file_is_logged_as_starting_from_empty() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        let (result, logs) = logged(|| ensure_module_decl(&path, "pub mod post;"));
        result.unwrap();
        assert!(logs.contains("no file yet; starting from empty"), "{logs}");
    }

    #[test]
    fn gated_logs_that_it_added_the_declaration() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        let (result, logs) = logged(|| ensure_gated_module_decl(&path, "sync", "pub mod slices;"));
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
        let added = ensure_gated_module_decl(&path, "sync", "pub mod slices;").unwrap();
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
        let added = ensure_gated_module_decl(&path, "sync", "pub mod slices;").unwrap();
        assert!(!added);
        assert_eq!(fs::read_to_string(&path).unwrap(), root);
    }

    #[test]
    fn gated_logs_that_an_existing_declaration_was_left() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lib.rs");
        fs::write(&path, "pub mod slices;\n").unwrap();
        let (result, logs) = logged(|| ensure_gated_module_decl(&path, "sync", "pub mod slices;"));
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
        let added = ensure_gated_module_decl(&path, "sync", "pub mod slices;").unwrap();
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
        let added = ensure_gated_module_decl(&path, "sync", "pub mod slices;").unwrap();
        assert!(added);
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("\npub mod slices;\n")
        );
    }

    #[test]
    fn a_failure_is_logged_with_its_error() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("models"), "a file, not a directory").unwrap();
        let path = tmp.path().join("models").join("mod.rs");
        let (result, logs) = logged(|| ensure_module_decl(&path, "pub mod post;"));
        assert!(matches!(result, Err(CliError::Io { .. })), "{result:?}");
        assert!(logs.contains("error=") && logs.contains("Io"), "{logs}");
    }

    #[test]
    fn gated_a_failure_is_logged_with_its_error() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("src"), "a file, not a directory").unwrap();
        let path = tmp.path().join("src").join("lib.rs");
        let (result, logs) = logged(|| ensure_gated_module_decl(&path, "sync", "pub mod slices;"));
        assert!(matches!(result, Err(CliError::Io { .. })), "{result:?}");
        assert!(logs.contains("error=") && logs.contains("Io"), "{logs}");
    }
}
