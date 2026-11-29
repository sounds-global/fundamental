//! [`MessageSource`]: one source-language file of a domain's messages, read to add a message to.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fundamental_messages_build::signatures;
use tracing::{debug, instrument};

use super::MessageId;
use crate::CliError;
use crate::helpers::DomainMessages;

/// A source-language MessageFormat 2 file of a domain crate and the ids it declares, read before
/// anything is written.
#[derive(Debug)]
pub(crate) struct MessageSource {
    path: PathBuf,
    text: String,
    ids: Vec<String>,
}

impl MessageSource {
    /// The file at `path` of the crate `package`, or, when there is none yet, the file a new
    /// domain starts with, which declares no message.
    ///
    /// # Errors
    /// [`CliError::Io`] when the file exists but cannot be read; [`CliError::MessagesUnreadable`]
    /// when it is not MessageFormat 2, with each problem.
    #[instrument(skip_all, fields(path = %path.display(), package), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn read(path: &Path, package: &str) -> Result<Self, CliError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                debug!("no source-language file yet; starting from an empty one");
                DomainMessages::STARTING_SOURCE.to_owned()
            }
            Err(e) => {
                return Err(CliError::Io {
                    path: path.display().to_string(),
                    reason: e.to_string(),
                });
            }
        };
        let ids = ids_of(&text).map_err(|problems| CliError::MessagesUnreadable {
            package: package.to_owned(),
            problems: format!("{}: {}", path.display(), problems.join("; ")),
        })?;
        debug!(declared = ids.len(), "read the source-language file");
        Ok(Self {
            path: path.to_path_buf(),
            text,
            ids,
        })
    }

    /// Where the file lies.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the file declares the message `id`.
    pub(crate) fn declares(&self, id: &MessageId) -> bool {
        self.ids.iter().any(|declared| declared == id.as_str())
    }

    /// The file's text with the message `id` added, saying `text`: at the end of its section, or
    /// in a new section at the end of the file, or, for an id without a dot, at the end of the
    /// messages above the first section. Nothing is written.
    ///
    /// # Errors
    /// [`CliError::InvalidMessageText`] when `text` spans more than one line, is not a
    /// MessageFormat 2 message, or does not read back as exactly the one message added.
    #[instrument(skip(self), fields(path = %self.path.display(), id = id.as_str()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn adding(&self, id: &MessageId, text: &str) -> Result<String, CliError> {
        let refuse = |problems: String| CliError::InvalidMessageText {
            id: id.as_str().to_owned(),
            problems,
        };
        if text.contains(['\n', '\r']) {
            return Err(refuse("it spans more than one line".to_owned()));
        }
        if text.trim().is_empty() {
            return Err(refuse("it is empty".to_owned()));
        }
        let added = with_line(&self.text, id, &format!("{} = {text}", id.key()));
        let ids = ids_of(&added).map_err(|problems| refuse(problems.join("; ")))?;
        let mut expected = self.ids.clone();
        expected.push(id.as_str().to_owned());
        expected.sort();
        let mut read_back = ids;
        read_back.sort();
        if read_back != expected {
            return Err(refuse(format!(
                "the file would declare {read_back:?} rather than the messages it had and `{}`",
                id.as_str()
            )));
        }
        Ok(added)
    }
}

/// The ids `text` declares, or each problem it has.
fn ids_of(text: &str) -> Result<Vec<String>, Vec<String>> {
    Ok(signatures(text)?
        .into_iter()
        .map(|signature| signature.id)
        .collect())
}

/// `source` with `line` placed as the message `id`, in its section.
fn with_line(source: &str, id: &MessageId, line: &str) -> String {
    let mut lines: Vec<&str> = source.lines().collect();
    let body = lines
        .iter()
        .position(|held| held.trim() == "---")
        .map_or(0, |at| at + 1);
    let is_header = |held: &str| held.starts_with('[');
    let next_header = |lines: &[&str], from: usize| {
        (from..lines.len())
            .find(|&at| is_header(lines[at]))
            .unwrap_or(lines.len())
    };
    let section = match id.section() {
        None => Some((body, next_header(&lines, body))),
        Some(name) => {
            let header = format!("[{name}]");
            (body..lines.len())
                .find(|&at| lines[at].trim() == header)
                .map(|at| (at + 1, next_header(&lines, at + 1)))
        }
    };
    match section {
        Some((start, end)) => {
            let at = (start..end)
                .rev()
                .find(|&at| {
                    let held = lines[at].trim();
                    !held.is_empty() && !held.starts_with('#')
                })
                .map_or(start, |last| last + 1);
            lines.insert(at, line);
        }
        None => {
            while lines.len() > body && lines.last().is_some_and(|held| held.trim().is_empty()) {
                lines.pop();
            }
            if lines.len() > body {
                lines.push("");
            }
            let header = format!("[{}]", id.section().unwrap_or_default());
            let mut out = lines.join("\n");
            if !out.is_empty() {
                out.push('\n');
            }
            return format!("{out}{header}\n{line}\n");
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;

    const PANEL: &str = "@locale en\n---\ntitle = Title\n\n[panel]\n# The act.\nsave = Save\n\n# A word.\n[kind]\nmilestone = Milestone\n";

    fn source(text: &str) -> (TempDir, MessageSource) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("messages.mf2");
        fs::write(&path, text).unwrap();
        let read = MessageSource::read(&path, "domain_shop").unwrap();
        (dir, read)
    }

    fn id(value: &str) -> MessageId {
        MessageId::parse(value).unwrap()
    }

    #[test]
    fn a_message_joins_the_end_of_its_section() {
        let (_dir, panel) = source(PANEL);
        let added = panel.adding(&id("panel.cancel"), "Cancel").unwrap();
        assert!(
            added
                .contains("[panel]\n# The act.\nsave = Save\ncancel = Cancel\n\n# A word.\n[kind]"),
            "{added}"
        );
    }

    #[test]
    fn a_message_of_a_new_section_is_listed_under_it_at_the_end() {
        let (_dir, panel) = source(PANEL);
        let added = panel.adding(&id("notice.body"), "Body").unwrap();
        assert!(
            added.ends_with("milestone = Milestone\n\n[notice]\nbody = Body\n"),
            "{added}"
        );
    }

    #[test]
    fn a_message_without_a_dot_joins_the_messages_above_the_first_section() {
        let (_dir, panel) = source(PANEL);
        let added = panel.adding(&id("subtitle"), "Subtitle").unwrap();
        assert!(
            added.contains("---\ntitle = Title\nsubtitle = Subtitle\n\n[panel]"),
            "{added}"
        );
    }

    #[test]
    fn the_first_message_of_an_empty_file_follows_its_front_matter() {
        let (_dir, empty) = source(DomainMessages::STARTING_SOURCE);
        assert_eq!(
            empty.adding(&id("panel.save"), "Save").unwrap(),
            "@locale en\n---\n[panel]\nsave = Save\n"
        );
    }

    #[test]
    fn a_text_with_a_placeholder_is_kept_as_it_is() {
        let (_dir, empty) = source(DomainMessages::STARTING_SOURCE);
        let added = empty.adding(&id("greeting"), "Hello {$name}").unwrap();
        assert!(added.contains("greeting = Hello {$name}\n"), "{added}");
    }

    #[test]
    fn a_declared_message_is_found() {
        let (_dir, panel) = source(PANEL);
        assert!(panel.declares(&id("panel.save")));
        assert!(!panel.declares(&id("panel.cancel")));
    }

    #[test]
    fn a_file_that_is_not_there_starts_empty() {
        let dir = TempDir::new().unwrap();
        let read = MessageSource::read(&dir.path().join("none.mf2"), "domain_shop").unwrap();
        assert!(!read.declares(&id("panel.save")));
    }

    #[test]
    fn a_file_that_is_not_message_format_is_refused() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("messages.mf2");
        fs::write(&path, "@locale en\n---\nbroken = {{unclosed\n").unwrap();
        let error = MessageSource::read(&path, "domain_shop").expect_err("broken");
        assert!(
            matches!(&error, CliError::MessagesUnreadable { package, .. } if package == "domain_shop"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_076");
    }

    #[test]
    fn a_text_that_is_not_message_format_is_refused() {
        let (_dir, empty) = source(DomainMessages::STARTING_SOURCE);
        let error = empty
            .adding(&id("greeting"), "Hello {oops")
            .expect_err("an unclosed placeholder");
        assert!(
            matches!(&error, CliError::InvalidMessageText { id, .. } if id == "greeting"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_100");
        assert_eq!(error.http_status_code(), 400);
    }

    #[test]
    fn a_text_of_two_lines_is_refused() {
        let (_dir, empty) = source(DomainMessages::STARTING_SOURCE);
        let error = empty
            .adding(&id("greeting"), "Hello\nother = Sneaked in")
            .expect_err("two lines");
        assert!(
            matches!(&error, CliError::InvalidMessageText { problems, .. }
                if problems == "it spans more than one line"),
            "{error:?}"
        );
    }

    #[test]
    fn an_empty_text_is_refused() {
        let (_dir, empty) = source(DomainMessages::STARTING_SOURCE);
        assert!(matches!(
            empty.adding(&id("greeting"), " "),
            Err(CliError::InvalidMessageText { .. })
        ));
    }
}
