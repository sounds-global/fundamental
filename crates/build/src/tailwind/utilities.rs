//! [`utilities`] — the stylesheet of the utilities a set of sources names.

use std::env::temp_dir;
use std::fs::{read_to_string, write};
use std::path::Path;

use tracing::field::{Empty, display};
use tracing::{Span, debug, instrument};

use super::compile;
use super::run::ScratchDir;
use crate::BuildError;

type Result<T> = std::result::Result<T, BuildError>;

/// The stylesheet of the utilities `sources` name, over Tailwind's own theme, without preflight.
///
/// # Errors
/// As [`compile`], [`BuildError::TailwindSpawn`] among them when a program it needs cannot be
/// started, and [`BuildError::TailwindIo`] when the scratch directory cannot be made or written,
/// or the stylesheet cannot be read back.
#[instrument(skip_all, fields(sources = sources.len()))]
pub fn utilities(sources: &[&Path]) -> Result<String> {
    utilities_in(&temp_dir(), sources, compile)
}

/// [`utilities`] with its scratch directory under `scratch_root` and its stylesheet built by
/// `build_stylesheet`; the scratch directory is removed on every path out.
#[instrument(
    skip_all,
    fields(scratch_root = %scratch_root.display(), sources = sources.len(), dir = Empty)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn utilities_in(
    scratch_root: &Path,
    sources: &[&Path],
    build_stylesheet: impl FnOnce(&Path, &Path) -> Result<()>,
) -> Result<String> {
    let dir = ScratchDir::create(scratch_root, "fundamental-tailwind")?;
    Span::current().record("dir", display(dir.path().display()));
    let input = dir.path().join("input.css");
    let output = dir.path().join("output.css");
    write(&input, utilities_input(sources)).map_err(|e| BuildError::tailwind_io(&input, e))?;
    build_stylesheet(&input, &output)?;
    let css = read_to_string(&output).map_err(|e| BuildError::tailwind_io(&output, e))?;
    debug!(bytes = css.len(), "utilities stylesheet read back");
    Ok(css)
}

/// The `input.css` of [`utilities`]: Tailwind's theme and utilities, and one `@source` line for
/// each of `sources`.
fn utilities_input(sources: &[&Path]) -> String {
    let lines: String = sources
        .iter()
        .map(|source| format!("@source \"{}\";\n", source.display()))
        .collect();
    format!("@import \"tailwindcss/theme.css\";\n@import \"tailwindcss/utilities.css\";\n{lines}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::read_dir;
    use std::io::ErrorKind;

    use fundamental_core::Error as _;
    use tracing_test::traced_test;

    use crate::tailwind::run::tests::assert_tailwind_io;

    #[test]
    fn a_refused_utilities_compile_leaves_no_scratch_directory() {
        let root = tempfile::tempdir().unwrap();

        let refused = utilities_in(root.path(), &[Path::new("src")], |input, _| {
            Err(BuildError::tailwind(
                input.display().to_string(),
                "tailwindcss refused it",
            ))
        });

        let Err(error @ BuildError::Tailwind { .. }) = refused else {
            panic!("expected BuildError::Tailwind, got {refused:?}");
        };
        assert_eq!(error.error_code(), "BUILD_038");
        assert_eq!(error.http_status_code(), 500);
        assert_eq!(
            read_dir(root.path()).unwrap().count(),
            0,
            "the scratch directory is removed after a refusal"
        );
    }

    #[test]
    fn utilities_reads_back_the_compiled_stylesheet_and_removes_its_scratch_directory() {
        let root = tempfile::tempdir().unwrap();

        let css = utilities_in(root.path(), &[Path::new("src")], |input, output| {
            let written = read_to_string(input).unwrap();
            assert!(written.contains("@source \"src\";"), "{written}");
            write(output, ".p-4{padding:1rem}").unwrap();
            Ok(())
        });

        assert_eq!(css.unwrap(), ".p-4{padding:1rem}");
        assert_eq!(read_dir(root.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_stylesheet_that_cannot_be_read_back_is_a_tailwind_io_error() {
        let root = tempfile::tempdir().unwrap();
        let mut expected = None;

        let failed = utilities_in(root.path(), &[Path::new("src")], |_, output| {
            expected = Some(output.to_path_buf());
            Ok(())
        });

        let (path, kind) = assert_tailwind_io(failed);
        assert_eq!(kind, ErrorKind::NotFound);
        assert_eq!(Some(path), expected);
    }

    #[test]
    fn a_failed_read_back_still_removes_the_scratch_directory() {
        let root = tempfile::tempdir().unwrap();

        let failed = utilities_in(root.path(), &[Path::new("src")], |_, _| Ok(()));

        assert!(failed.is_err(), "{failed:?}");
        assert_eq!(
            read_dir(root.path()).unwrap().count(),
            0,
            "the scratch directory is removed after a failed read-back"
        );
    }

    #[traced_test]
    #[test]
    fn a_utilities_span_carries_its_sources_and_scratch_directory() {
        let root = tempfile::tempdir().unwrap();
        let mut scratch = None;

        utilities_in(
            root.path(),
            &[Path::new("src"), Path::new("pages")],
            |input, output| {
                scratch = input.parent().map(Path::to_path_buf);
                write(output, "").unwrap();
                Ok(())
            },
        )
        .unwrap();

        let scratch = scratch.unwrap();
        assert!(logs_contain("utilities_in"));
        assert!(logs_contain("sources=2"));
        assert!(logs_contain(&format!("dir={}", scratch.display())));
    }
}
