//! The lock every manifest editor holds while it writes.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

use tracing::debug;

use crate::ManifestError;

/// An exclusive lock on a project's manifest, held for as long as the value lives; in its own
/// file, since a lock on the manifest would be lost when it is renamed over.
pub(crate) struct EditLock {
    file: File,
}

impl EditLock {
    /// Waits for, then takes, the lock of the manifest in `source_dir`.
    ///
    /// The lock lives in `source_dir/.fun/`, which ignores itself: a `.gitignore` holding `*` is
    /// written there when none is, so the lock file never shows in the project's Git status.
    pub(crate) fn acquire(source_dir: &Path) -> Result<Self, ManifestError> {
        let directory = source_dir.join(".fun");
        fs::create_dir_all(&directory).map_err(|error| ManifestError::io(&directory, &error))?;
        ignore_itself(&directory)?;
        let path = directory.join("manifest.lock");
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|error| ManifestError::io(&path, &error))?;
        debug!(lock = %path.display(), "waiting for the manifest lock");
        file.lock()
            .map_err(|error| ManifestError::io(&path, &error))?;
        Ok(Self { file })
    }
}

impl Drop for EditLock {
    fn drop(&mut self) {
        if let Err(error) = self.file.unlock() {
            debug!(%error, "manifest lock released by closing it instead");
        }
    }
}

/// Writes `directory/.gitignore` holding `*` unless a `.gitignore` is already there, which is
/// left as it is.
fn ignore_itself(directory: &Path) -> Result<(), ManifestError> {
    let path = directory.join(".gitignore");
    let written =
        write_if_missing(&path, b"*\n").map_err(|error| ManifestError::io(&path, &error))?;
    debug!(gitignore = %path.display(), written, "the folder ignores itself");
    Ok(())
}

/// Writes `contents` to a new file at `path`; `false` when a file is already there, untouched.
fn write_if_missing(path: &Path, contents: &[u8]) -> io::Result<bool> {
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => file.write_all(contents).map(|()| true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::EditLock;

    #[test]
    fn acquire_writes_a_gitignore_that_ignores_the_folder() {
        let project = tempfile::tempdir().expect("a temporary project directory");

        let _lock = EditLock::acquire(project.path()).expect("the lock is taken");

        let ignore = fs::read_to_string(project.path().join(".fun/.gitignore"))
            .expect("acquire writes .fun/.gitignore");
        assert_eq!(ignore.lines().collect::<Vec<_>>(), ["*"]);
    }

    #[test]
    fn acquire_leaves_an_existing_gitignore_untouched() {
        let project = tempfile::tempdir().expect("a temporary project directory");
        let directory = project.path().join(".fun");
        fs::create_dir_all(&directory).expect("the .fun directory is made");
        fs::write(directory.join(".gitignore"), "manifest.lock\n").expect("a .gitignore is there");

        let _lock = EditLock::acquire(project.path()).expect("the lock is taken");

        let ignore = fs::read_to_string(directory.join(".gitignore")).expect("it is still there");
        assert_eq!(ignore, "manifest.lock\n");
    }
}
