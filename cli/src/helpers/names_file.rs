//! [`NamesFile`]: an app's committed `names.lock`, the stored names it has mounted.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tracing::instrument;

use super::{StoredName, StoredNameKind, read_if_present, write_file};
use crate::CliError;

/// An app's `names.lock`, beside its `Cargo.toml`: a line `<kind> <name>` for each job, slice
/// and projection name the app has mounted.
///
/// The mount macros read it when the app compiles and fail the build for a name it holds that
/// is no longer mounted. `fun` only ever adds to it.
#[derive(Debug)]
pub(crate) struct NamesFile {
    path: PathBuf,
    /// The file as it is, when there is one.
    text: Option<String>,
    recorded: BTreeSet<StoredName>,
}

impl NamesFile {
    /// The file's name.
    pub(crate) const NAME: &'static str = "names.lock";

    /// What a new file opens with.
    pub(crate) const HEADER: &'static str = "\
# The stored names this app mounts: its jobs, slices and projections.
# `fun dev` and `fun build` add a line for each new name; nothing removes one.
# A name here that the app no longer mounts fails its build. Pin the name on a renamed
# function with `name = \"…\"`, or list it in the mount macro's `retired = [\"…\"]`.
";

    /// The names file of the app crate at `app_dir`, read; one that is not there yet holds
    /// nothing.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the file cannot be read, [`CliError::NamesFileShape`] when a
    /// line of it is not `<kind> <name>`.
    #[instrument(level = "debug", fields(app_dir = %app_dir.display()))]
    pub(crate) fn of_app(app_dir: &Path) -> Result<Self, CliError> {
        let path = app_dir.join(Self::NAME);
        let text = read_if_present(&path)?;
        let recorded = match &text {
            Some(text) => recorded_in(text, &path)?,
            None => BTreeSet::new(),
        };
        Ok(Self {
            path,
            text,
            recorded,
        })
    }

    /// Whether the app has the file.
    pub(crate) fn exists(&self) -> bool {
        self.text.is_some()
    }

    /// The names of `mounted` the file does not hold, in order.
    pub(crate) fn missing(&self, mounted: &BTreeSet<StoredName>) -> Vec<StoredName> {
        mounted.difference(&self.recorded).cloned().collect()
    }

    /// Adds the names of `mounted` the file does not hold, each on a line after those it has,
    /// and answers with them. A file that is not there yet is written with its header. No line
    /// is changed or removed, and a file that holds every name is left untouched.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the file cannot be written.
    #[instrument(level = "debug", skip_all, fields(path = %self.path.display()))]
    pub(crate) fn record(
        &self,
        mounted: &BTreeSet<StoredName>,
    ) -> Result<Vec<StoredName>, CliError> {
        let missing = self.missing(mounted);
        if missing.is_empty() && self.exists() {
            return Ok(missing);
        }
        let mut text = self.text.clone().unwrap_or_else(|| Self::HEADER.to_owned());
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        for name in &missing {
            text.push_str(&name.line());
            text.push('\n');
        }
        write_file(&self.path, &text)?;
        Ok(missing)
    }
}

/// The names `text`, the file at `path`, holds; a blank line or one starting with `#` says
/// nothing.
///
/// # Errors
/// [`CliError::NamesFileShape`] for the first line that is not `<kind> <name>`.
#[instrument(level = "debug", skip_all, fields(path = %path.display()))]
fn recorded_in(text: &str, path: &Path) -> Result<BTreeSet<StoredName>, CliError> {
    let mut recorded = BTreeSet::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace();
        let kind = words.next().and_then(StoredNameKind::of_word);
        match (kind, words.next(), words.next()) {
            (Some(kind), Some(name), None) => {
                recorded.insert(StoredName::new(kind, name));
            }
            _ => {
                return Err(CliError::NamesFileShape {
                    path: path.display().to_string(),
                    line: index.saturating_add(1),
                    text: line.to_owned(),
                });
            }
        }
    }
    Ok(recorded)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental::Error as _;
    use tempfile::TempDir;

    use super::*;

    fn names(listed: &[(StoredNameKind, &str)]) -> BTreeSet<StoredName> {
        listed
            .iter()
            .map(|(kind, name)| StoredName::new(*kind, *name))
            .collect()
    }

    fn app_with(text: Option<&str>) -> TempDir {
        let dir = TempDir::new().expect("tempdir");
        if let Some(text) = text {
            fs::write(dir.path().join(NamesFile::NAME), text).expect("write");
        }
        dir
    }

    fn read(dir: &TempDir) -> String {
        fs::read_to_string(dir.path().join(NamesFile::NAME)).expect("the file is there")
    }

    #[test]
    fn an_app_without_the_file_has_every_mounted_name_missing() {
        let dir = app_with(None);
        let file = NamesFile::of_app(dir.path()).expect("readable");
        assert!(!file.exists());
        let mounted = names(&[(StoredNameKind::Job, "lapse_hold")]);
        assert_eq!(
            file.missing(&mounted),
            [StoredName::new(StoredNameKind::Job, "lapse_hold")]
        );
    }

    #[test]
    fn recording_writes_a_new_file_with_its_header_and_each_name_in_order() {
        let dir = app_with(None);
        let file = NamesFile::of_app(dir.path()).expect("readable");
        let mounted = names(&[
            (StoredNameKind::Slice, "mine"),
            (StoredNameKind::Job, "send_reminder"),
            (StoredNameKind::Job, "lapse_hold"),
        ]);
        let added = file.record(&mounted).expect("written");
        assert_eq!(added.len(), 3);
        assert_eq!(
            read(&dir),
            format!(
                "{}job lapse_hold\njob send_reminder\nslice mine\n",
                NamesFile::HEADER
            )
        );
    }

    #[test]
    fn an_app_that_mounts_nothing_still_gets_the_file() {
        let dir = app_with(None);
        let file = NamesFile::of_app(dir.path()).expect("readable");
        assert!(file.record(&BTreeSet::new()).expect("written").is_empty());
        assert_eq!(read(&dir), NamesFile::HEADER);
    }

    #[test]
    fn recording_adds_new_names_after_the_lines_there_and_removes_nothing() {
        let before = "# ours\njob gone_from_the_code\n\nslice mine";
        let dir = app_with(Some(before));
        let file = NamesFile::of_app(dir.path()).expect("readable");
        let mounted = names(&[
            (StoredNameKind::Slice, "mine"),
            (StoredNameKind::Projection, "summarize_channel"),
        ]);
        let added = file.record(&mounted).expect("written");
        assert_eq!(
            added,
            [StoredName::new(
                StoredNameKind::Projection,
                "summarize_channel"
            )]
        );
        assert_eq!(
            read(&dir),
            format!("{before}\nprojection summarize_channel\n")
        );
    }

    #[test]
    fn a_file_that_holds_every_mounted_name_is_left_untouched() {
        let before = "job lapse_hold\r\n";
        let dir = app_with(Some(before));
        let file = NamesFile::of_app(dir.path()).expect("readable");
        let mounted = names(&[(StoredNameKind::Job, "lapse_hold")]);
        assert!(file.missing(&mounted).is_empty());
        assert!(file.record(&mounted).expect("nothing to write").is_empty());
        assert_eq!(read(&dir), before);
    }

    #[test]
    fn a_line_that_is_not_a_kind_and_a_name_is_refused_with_the_file_and_the_line() {
        let dir = app_with(Some("job lapse_hold\ntable holds\n"));
        let err = NamesFile::of_app(dir.path()).expect_err("`table` is no kind");
        assert_eq!(err.error_code(), "CLI_109");
        let message = err.to_string();
        assert!(message.contains("names.lock"), "{message}");
        assert!(message.contains("line 2"), "{message}");
        assert!(message.contains("`table holds`"), "{message}");
    }

    #[test]
    fn a_line_with_more_than_a_kind_and_a_name_is_refused() {
        let dir = app_with(Some("job lapse hold\n"));
        let err = NamesFile::of_app(dir.path()).expect_err("two names on one line");
        assert_eq!(err.error_code(), "CLI_109");
    }
}
