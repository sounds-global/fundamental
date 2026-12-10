//! [`ScratchDir`] — a scratch directory this process owns — and [`run`], which gives each
//! `tailwindcss` it starts a temp directory of its own.

use std::fs::{create_dir_all, remove_dir_all};
use std::path::{Path, PathBuf};
use std::process::{Command, id};
use std::sync::atomic::{AtomicU32, Ordering};

use tracing::field::{Empty, display};
use tracing::{Span, debug, instrument, warn};

use crate::BuildError;

type Result<T> = std::result::Result<T, BuildError>;

/// A scratch directory this process made and owns: it is removed when the guard drops, so
/// every path out of its holder, early returns included, cleans it up.
///
/// `tempfile::TempDir` would do the same, but it is only a dev-dependency here, and its `Drop`
/// ignores a failed removal without a word.
pub(super) struct ScratchDir(PathBuf);

impl ScratchDir {
    /// Makes a directory under `root` no other call in this process or any other names.
    #[instrument(skip_all, fields(root = %root.display(), prefix = %prefix, dir = Empty))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "straight-line; the span's and the event's expansions are counted"
    )]
    pub(super) fn create(root: &Path, prefix: &str) -> Result<Self> {
        let dir = unique_path(root, prefix);
        Span::current().record("dir", display(dir.display()));
        create_dir_all(&dir).map_err(|e| BuildError::tailwind_io(&dir, e))?;
        debug!("scratch directory made");
        Ok(Self(dir))
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchDir {
    /// Removes the directory, warning when it is left behind.
    fn drop(&mut self) {
        if let Err(error) = remove_dir_all(&self.0) {
            warn!(dir = %self.0.display(), %error, "the scratch directory was left behind");
        }
    }
}

/// Runs `binary` on `input` with a temp directory of its own under `scratch_root`: the
/// standalone `tailwindcss` is a Bun executable that extracts its native addon to a fixed name
/// under the temp directory, so two processes sharing one race on that file and one fails to
/// load it. The directory is `binary`'s `TMPDIR`, `binary` runs from `input`'s directory, and
/// the directory is removed on every path out.
#[instrument(
    skip_all,
    fields(binary = %binary.display(), input = %input.display(), temp_dir = Empty)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
pub(super) fn run(binary: &Path, input: &Path, output: &Path, scratch_root: &Path) -> Result<()> {
    let temp_dir = ScratchDir::create(scratch_root, "fundamental-tailwind-tmp")?;
    Span::current().record("temp_dir", display(temp_dir.path().display()));
    let ran = Command::new(binary)
        .env("TMPDIR", temp_dir.path())
        .arg("--input")
        .arg(input)
        .arg("--output")
        .arg(output)
        .current_dir(input.parent().unwrap_or_else(|| Path::new(".")))
        .output()
        .map_err(|e| BuildError::tailwind_spawn(binary, e))?;
    if !ran.status.success() {
        let said = String::from_utf8_lossy(&ran.stderr);
        return Err(BuildError::tailwind(
            input.display().to_string(),
            format!("tailwindcss refused it: {}", said.trim()),
        ));
    }
    debug!(output = %output.display(), "stylesheet compiled");
    Ok(())
}

/// A path under `root` that no other call in this process or any other names: `prefix`, the
/// process id and a per-process count.
pub(super) fn unique_path(root: &Path, prefix: &str) -> PathBuf {
    static RUN: AtomicU32 = AtomicU32::new(0);
    root.join(format!(
        "{prefix}-{}-{}",
        id(),
        RUN.fetch_add(1, Ordering::Relaxed)
    ))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::env::temp_dir;
    use std::error::Error as _;
    use std::fmt::Debug;
    use std::fs::{read_to_string, write};
    use std::io::{Error as IoError, ErrorKind};

    use fundamental_core::Error as _;
    use tracing_test::traced_test;

    /// A stand-in `tailwindcss` in `dir` running `script`.
    #[cfg(unix)]
    fn stand_in(dir: &Path, script: &str) -> PathBuf {
        use std::fs::{Permissions, set_permissions};
        use std::os::unix::fs::PermissionsExt;
        let binary = dir.join("tailwindcss");
        write(&binary, script).unwrap();
        set_permissions(&binary, Permissions::from_mode(0o755)).unwrap();
        binary
    }

    /// A stand-in `tailwindcss` that writes the `TMPDIR` it was given to its `--output`, then
    /// exits with `code`.
    #[cfg(unix)]
    fn reporting_tmpdir(dir: &Path, code: u8) -> PathBuf {
        stand_in(
            dir,
            &format!("#!/bin/sh\nprintf '%s' \"$TMPDIR\" > \"$4\"\nexit {code}\n"),
        )
    }

    /// A run of `binary` that succeeds, the `TMPDIR` it reported read back from its output.
    #[cfg(unix)]
    fn reported_tmpdir(dir: &Path, binary: &Path, name: &str) -> String {
        let input = dir.join("input.css");
        write(&input, "").unwrap();
        let output = dir.join(name);
        run(binary, &input, &output, &temp_dir()).unwrap();
        read_to_string(output).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn no_two_runs_share_a_temp_directory() {
        let dir = tempfile::tempdir().unwrap();
        let binary = reporting_tmpdir(dir.path(), 0);

        let first = reported_tmpdir(dir.path(), &binary, "first");
        let second = reported_tmpdir(dir.path(), &binary, "second");

        assert!(!first.is_empty(), "the process is given a TMPDIR");
        assert_ne!(Path::new(&first), temp_dir());
        assert_ne!(first, second);
    }

    #[cfg(unix)]
    #[test]
    fn a_run_removes_its_temp_directory_afterwards() {
        let dir = tempfile::tempdir().unwrap();
        let binary = reporting_tmpdir(dir.path(), 0);

        let temp = reported_tmpdir(dir.path(), &binary, "output");

        assert!(!temp.is_empty(), "the process is given a TMPDIR");
        assert!(
            !Path::new(&temp).exists(),
            "{temp} is removed after the run"
        );
    }

    #[cfg(unix)]
    #[traced_test]
    #[test]
    fn a_runs_span_carries_its_temp_directory() {
        let dir = tempfile::tempdir().unwrap();
        let binary = reporting_tmpdir(dir.path(), 0);

        let temp = reported_tmpdir(dir.path(), &binary, "output");

        assert!(logs_contain(&format!("temp_dir={temp}")));
    }

    #[cfg(unix)]
    #[test]
    fn a_refused_run_still_removes_its_temp_directory() {
        let dir = tempfile::tempdir().unwrap();
        let binary = reporting_tmpdir(dir.path(), 1);
        let input = dir.path().join("input.css");
        write(&input, "").unwrap();
        let output = dir.path().join("output");

        let refused = run(&binary, &input, &output, &temp_dir());

        assert!(
            matches!(refused, Err(BuildError::Tailwind { .. })),
            "{refused:?}"
        );
        let temp = read_to_string(output).unwrap();
        assert!(!temp.is_empty());
        assert!(
            !Path::new(&temp).exists(),
            "{temp} is removed after a refusal"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_run_whose_temp_directory_cannot_be_made_fails_without_running() {
        let dir = tempfile::tempdir().unwrap();
        let binary = reporting_tmpdir(dir.path(), 0);
        let input = dir.path().join("input.css");
        write(&input, "").unwrap();
        let output = dir.path().join("output");
        let not_a_directory = dir.path().join("plain-file");
        write(&not_a_directory, "").unwrap();

        let failed = run(&binary, &input, &output, &not_a_directory);

        let Err(BuildError::TailwindIo { path, .. }) = failed else {
            panic!("expected BuildError::TailwindIo, got {failed:?}");
        };
        assert!(path.starts_with(&not_a_directory), "{}", path.display());
        assert!(!output.exists(), "tailwindcss is not started");
    }

    /// Runs `run` on a binary that does not exist, returning that binary's path and the error.
    fn run_missing_binary() -> (PathBuf, BuildError) {
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("no-such-tailwindcss");
        let input = dir.path().join("input.css");
        write(&input, "").unwrap();
        let failed = run(&binary, &input, &dir.path().join("output"), &temp_dir());
        (binary, failed.unwrap_err())
    }

    #[test]
    fn a_binary_that_cannot_be_started_is_a_tailwind_spawn_error_with_its_code() {
        let (_, error) = run_missing_binary();

        assert!(
            matches!(error, BuildError::TailwindSpawn { .. }),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "BUILD_042");
        assert_eq!(error.http_status_code(), 500);
    }

    #[test]
    fn a_binary_that_cannot_be_started_names_its_program_and_keeps_its_io_error() {
        let (binary, error) = run_missing_binary();

        let BuildError::TailwindSpawn { program, source } = error else {
            panic!("expected BuildError::TailwindSpawn, got {error:?}");
        };
        assert_eq!(program, binary);
        assert_eq!(source.kind(), ErrorKind::NotFound);
    }

    #[cfg(unix)]
    #[traced_test]
    #[test]
    fn a_temp_directory_left_behind_is_warned_about() {
        let dir = tempfile::tempdir().unwrap();
        let binary = stand_in(dir.path(), "#!/bin/sh\nrm -rf \"$TMPDIR\"\n");
        let input = dir.path().join("input.css");
        write(&input, "").unwrap();

        run(&binary, &input, &dir.path().join("output"), &temp_dir()).unwrap();

        assert!(logs_contain("WARN"));
        assert!(logs_contain("the scratch directory was left behind"));
    }

    #[test]
    fn a_scratch_directory_exists_while_held_and_is_gone_once_dropped() {
        let root = tempfile::tempdir().unwrap();

        let scratch = ScratchDir::create(root.path(), "fundamental-tailwind").unwrap();
        let path = scratch.path().to_path_buf();
        assert!(path.is_dir(), "{} exists while held", path.display());
        assert_eq!(path.parent(), Some(root.path()));
        drop(scratch);

        assert!(!path.exists(), "{} is removed on drop", path.display());
    }

    /// The path of a [`BuildError::TailwindIo`], once its code, status and `io::Error` cause are
    /// the contract's.
    pub(in crate::tailwind) fn assert_tailwind_io(
        failed: Result<impl Debug>,
    ) -> (PathBuf, ErrorKind) {
        let Err(error @ BuildError::TailwindIo { .. }) = failed else {
            panic!("expected BuildError::TailwindIo, got {failed:?}");
        };
        assert_eq!(error.error_code(), "BUILD_041");
        assert_eq!(error.http_status_code(), 500);
        let kind = error
            .source()
            .and_then(|source| source.downcast_ref::<IoError>())
            .map(IoError::kind);
        let Some(kind) = kind else {
            panic!("the source is the io::Error: {error:?}");
        };
        let BuildError::TailwindIo { path, .. } = error else {
            unreachable!("matched as BuildError::TailwindIo above");
        };
        (path, kind)
    }

    #[test]
    fn a_scratch_directory_that_cannot_be_made_is_a_tailwind_io_error() {
        let root = tempfile::tempdir().unwrap();
        let not_a_directory = root.path().join("plain-file");
        write(&not_a_directory, "").unwrap();

        let failed = ScratchDir::create(&not_a_directory, "fundamental-tailwind");

        let (path, _) = assert_tailwind_io(failed.map(|scratch| scratch.path().to_path_buf()));
        assert!(path.starts_with(&not_a_directory), "{}", path.display());
    }

    #[traced_test]
    #[test]
    fn a_scratch_directorys_span_carries_its_root_prefix_and_path() {
        let root = tempfile::tempdir().unwrap();

        let scratch = ScratchDir::create(root.path(), "fundamental-tailwind").unwrap();

        assert!(logs_contain(&format!("root={}", root.path().display())));
        assert!(logs_contain("prefix=fundamental-tailwind"));
        assert!(logs_contain(&format!("dir={}", scratch.path().display())));
    }

    #[traced_test]
    #[test]
    fn a_scratch_directory_left_behind_is_warned_about_with_its_path_and_error() {
        let root = tempfile::tempdir().unwrap();
        let scratch = ScratchDir::create(root.path(), "fundamental-tailwind").unwrap();
        let path = scratch.path().to_path_buf();
        remove_dir_all(&path).unwrap();
        let error = remove_dir_all(&path).unwrap_err();

        drop(scratch);

        assert!(logs_contain("WARN"));
        assert!(logs_contain("the scratch directory was left behind"));
        assert!(logs_contain(&format!("dir={}", path.display())));
        assert!(logs_contain(&format!("error={error}")));
    }
}
