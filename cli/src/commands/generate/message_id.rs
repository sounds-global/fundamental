//! [`MessageId`]: the validated id of a generated message.

use tracing::instrument;

use crate::CliError;

/// The id of a message, `panel.save_for_owner`: dotted parts, each a lowercase letter then
/// lowercase letters, digits and underscores, so each is the Rust name the generated module
/// calls it by (`m::panel::save_for_owner()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MessageId {
    id: String,
}

impl MessageId {
    /// The message `value` names.
    ///
    /// # Errors
    /// [`CliError::InvalidMessageName`] for an empty value, an empty part, or a part that is not
    /// a lowercase letter then lowercase letters, digits and underscores.
    #[instrument(level = "debug", err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn parse(value: &str) -> Result<Self, CliError> {
        let refuse = |reason: String| CliError::InvalidMessageName {
            value: value.to_owned(),
            reason,
        };
        if value.is_empty() {
            return Err(refuse("it is empty".to_owned()));
        }
        for part in value.split('.') {
            let mut chars = part.chars();
            let Some(first) = chars.next() else {
                return Err(refuse("it has an empty part".to_owned()));
            };
            if !first.is_ascii_lowercase() {
                return Err(refuse(format!(
                    "the part `{part}` does not start with a lowercase letter"
                )));
            }
            if let Some(other) =
                chars.find(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_'))
            {
                return Err(refuse(format!("the part `{part}` holds `{other}`")));
            }
        }
        Ok(Self {
            id: value.to_owned(),
        })
    }

    /// The whole id: `panel.save_for_owner`.
    pub(crate) fn as_str(&self) -> &str {
        &self.id
    }

    /// The section the message is listed under, `panel.deep` for `panel.deep.save`; none for a
    /// message at the top of the file.
    pub(crate) fn section(&self) -> Option<&str> {
        self.id.rsplit_once('.').map(|(section, _)| section)
    }

    /// The message's own name within its section: `save_for_owner`.
    pub(crate) fn key(&self) -> &str {
        self.id
            .rsplit_once('.')
            .map_or(self.id.as_str(), |(_, key)| key)
    }

    /// The Rust path the generated module calls it by, below `m`: `panel::save_for_owner`.
    pub(crate) fn path(&self) -> String {
        self.id.replace('.', "::")
    }

    /// The text a message starts with when none is given: its key as words, the first one
    /// capitalised, `Save for owner`.
    pub(crate) fn default_text(&self) -> String {
        let words = self.key().replace('_', " ");
        let mut chars = words.trim().chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_ascii_uppercase().to_string() + chars.as_str()
        })
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;
    use crate::helpers::logged;

    fn refused(value: &str) -> String {
        match MessageId::parse(value).expect_err("an invalid id") {
            CliError::InvalidMessageName { reason, .. } => reason,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_dotted_id_names_its_section_and_its_key() {
        let id = MessageId::parse("panel.deep.save_for_owner").unwrap();
        assert_eq!(id.section(), Some("panel.deep"));
        assert_eq!(id.key(), "save_for_owner");
        assert_eq!(id.path(), "panel::deep::save_for_owner");
    }

    #[test]
    fn an_id_without_a_dot_lies_at_the_top_of_the_file() {
        let id = MessageId::parse("greeting").unwrap();
        assert_eq!(id.section(), None);
        assert_eq!(id.key(), "greeting");
    }

    #[test]
    fn the_default_text_is_the_key_as_words() {
        let id = MessageId::parse("panel.save_for_owner").unwrap();
        assert_eq!(id.default_text(), "Save for owner");
    }

    #[test]
    fn an_empty_id_is_refused() {
        assert_eq!(refused(""), "it is empty");
    }

    #[test]
    fn an_empty_part_is_refused() {
        assert_eq!(refused("panel..save"), "it has an empty part");
    }

    #[test]
    fn a_part_starting_with_a_capital_is_refused() {
        assert_eq!(
            refused("panel.Save"),
            "the part `Save` does not start with a lowercase letter"
        );
    }

    #[test]
    fn a_part_with_a_hyphen_is_refused() {
        assert_eq!(refused("save-it"), "the part `save-it` holds `-`");
    }

    #[test]
    fn the_refusal_carries_its_code_and_status() {
        let error = MessageId::parse("Bad").expect_err("a capital");
        assert_eq!(error.error_code(), "CLI_099");
        assert_eq!(error.http_status_code(), 400);
    }

    #[test]
    fn the_refused_value_is_recorded_on_the_span() {
        let (result, logs) = logged(|| MessageId::parse("Bad"));
        result.expect_err("a capital");
        assert!(logs.contains("value=\"Bad\""), "{logs}");
    }
}
