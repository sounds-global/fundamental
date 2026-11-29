//! [`SourceLanguage`]: the source language's messages of one domain crate, read to add one.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use tracing::{debug, instrument};

use super::{MessageId, MessageSource};
use crate::CliError;
use crate::helpers::DomainMessages;

/// Every source-language MessageFormat 2 file of a domain crate, `locales/en/*.mf2`, each read and
/// parsed once, and the one of them a new message is added to, `locales/en/messages.mf2`.
///
/// It owns the rule that a message's id is new across the whole source language, so a caller
/// adds a message through [`Self::adding`] alone.
#[derive(Debug)]
pub(crate) struct SourceLanguage {
    /// The files in name order; the target among them, or after them when it has no file yet.
    sources: Vec<MessageSource>,
    /// Where the target lies in `sources`.
    target: usize,
}

impl SourceLanguage {
    /// The source language's files of the crate `package` at `dir`, in name order; none when it
    /// has no source-language directory yet, which is logged. The target is the file a new
    /// domain starts with when there is none yet.
    ///
    /// # Errors
    /// [`CliError::Io`] when the directory or a file exists but cannot be listed or read;
    /// [`CliError::MessagesUnreadable`] when a file is not MessageFormat 2, with each problem.
    #[instrument(skip(dir), fields(dir = %dir.display()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn read(dir: &Path, package: &str) -> Result<Self, CliError> {
        let target_file = DomainMessages::source_file(dir);
        let mut sources = Vec::new();
        let mut target = None;
        for file in source_files(&DomainMessages::source_dir(dir))? {
            if file == target_file {
                target = Some(sources.len());
            }
            sources.push(MessageSource::read(&file, package)?);
        }
        let target = match target {
            Some(at) => at,
            None => {
                debug!("no target file yet among the source-language files; starting one");
                sources.push(MessageSource::read(&target_file, package)?);
                sources.len() - 1
            }
        };
        debug!(files = sources.len(), "read the source language");
        Ok(Self { sources, target })
    }

    /// The target file and its text with the message `id` added, saying `text`. Nothing is
    /// written.
    ///
    /// # Errors
    /// [`CliError::MessageExists`] naming the first file that declares `id`, checked before the
    /// text; [`CliError::InvalidMessageText`] when `text` is no one-line MessageFormat 2 message.
    #[instrument(skip(self), fields(id = id.as_str()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn adding(&self, id: &MessageId, text: &str) -> Result<(&Path, String), CliError> {
        self.refuse_declared(id)?;
        let target = &self.sources[self.target];
        Ok((target.path(), target.adding(id, text)?))
    }

    /// Refuses `id` when any source-language file already declares it.
    ///
    /// # Errors
    /// [`CliError::MessageExists`] naming the first file, in name order, that declares it.
    #[instrument(skip(self, id), fields(id = id.as_str()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    fn refuse_declared(&self, id: &MessageId) -> Result<(), CliError> {
        match self.sources.iter().find(|source| source.declares(id)) {
            Some(source) => Err(CliError::MessageExists {
                id: id.as_str().to_owned(),
                path: source.path().display().to_string(),
            }),
            None => Ok(()),
        }
    }
}

/// The `.mf2` files of the source language's directory `dir`, in name order; none when it does
/// not exist yet, which is logged.
///
/// # Errors
/// [`CliError::Io`] when the directory exists but cannot be listed.
#[instrument(fields(dir = %dir.display()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn source_files(dir: &Path) -> Result<Vec<PathBuf>, CliError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            debug!(dir = %dir.display(), "no source-language directory yet; no message declared");
            return Ok(Vec::new());
        }
        Err(e) => {
            return Err(CliError::Io {
                path: dir.display().to_string(),
                reason: e.to_string(),
            });
        }
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|e| CliError::Io {
                path: dir.display().to_string(),
                reason: e.to_string(),
            })?
            .path();
        if path.extension().is_some_and(|extension| extension == "mf2") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::write_file;

    fn crate_with(files: &[(&str, &str)]) -> TempDir {
        let dir = TempDir::new().unwrap();
        for (name, text) in files {
            write_file(&DomainMessages::source_dir(dir.path()).join(name), text).unwrap();
        }
        dir
    }

    fn read(dir: &TempDir) -> SourceLanguage {
        SourceLanguage::read(dir.path(), "domain_shop").unwrap()
    }

    fn id(value: &str) -> MessageId {
        MessageId::parse(value).unwrap()
    }

    #[test]
    fn a_message_another_file_declares_is_refused_naming_that_file() {
        let dir = crate_with(&[
            ("messages.mf2", DomainMessages::STARTING_SOURCE),
            ("panel.mf2", "@locale en\n---\n[panel]\nsave = Save\n"),
        ]);
        let error = read(&dir)
            .adding(&id("panel.save"), "Save")
            .expect_err("declared in panel.mf2");
        assert!(
            matches!(&error, CliError::MessageExists { id, path }
                if id == "panel.save" && path.ends_with("panel.mf2")),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_098");
        assert_eq!(error.http_status_code(), 409);
    }

    #[test]
    fn the_first_file_in_name_order_that_declares_it_is_named() {
        let dir = crate_with(&[
            ("b.mf2", "@locale en\n---\ntitle = Title\n"),
            ("a.mf2", "@locale en\n---\ntitle = Title\n"),
        ]);
        let error = read(&dir).adding(&id("title"), "Title").expect_err("twice");
        assert!(
            matches!(&error, CliError::MessageExists { path, .. } if path.ends_with("a.mf2")),
            "{error:?}"
        );
    }

    #[test]
    fn an_existing_id_is_refused_before_its_text_is_checked() {
        let dir = crate_with(&[("messages.mf2", "@locale en\n---\ntitle = Title\n")]);
        let error = read(&dir)
            .adding(&id("title"), "Hello {oops")
            .expect_err("declared");
        assert!(matches!(error, CliError::MessageExists { .. }), "{error:?}");
    }

    #[test]
    fn a_new_message_is_added_to_the_target_file() {
        let dir = crate_with(&[("messages.mf2", "@locale en\n---\ntitle = Title\n")]);
        let language = read(&dir);
        let (file, added) = language.adding(&id("subtitle"), "Subtitle").unwrap();
        assert_eq!(file, DomainMessages::source_file(dir.path()));
        assert_eq!(
            added,
            "@locale en\n---\ntitle = Title\nsubtitle = Subtitle\n"
        );
    }

    #[test]
    fn a_crate_without_a_source_language_directory_starts_from_an_empty_target() {
        let dir = TempDir::new().unwrap();
        let language = read(&dir);
        let (file, added) = language.adding(&id("panel.save"), "Save").unwrap();
        assert_eq!(file, DomainMessages::source_file(dir.path()));
        assert_eq!(added, "@locale en\n---\n[panel]\nsave = Save\n");
    }

    #[test]
    fn a_file_that_is_not_message_format_is_refused_when_read() {
        let dir = crate_with(&[("panel.mf2", "@locale en\n---\nbroken = {{unclosed\n")]);
        let error = SourceLanguage::read(dir.path(), "domain_shop").expect_err("broken");
        assert!(
            matches!(&error, CliError::MessagesUnreadable { problems, .. } if problems.contains("panel.mf2")),
            "{error:?}"
        );
    }

    #[test]
    fn a_file_of_another_extension_is_not_read() {
        let dir = crate_with(&[("notes.txt", "not a message file")]);
        assert!(read(&dir).adding(&id("title"), "Title").is_ok());
    }
}
