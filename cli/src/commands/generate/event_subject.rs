//! [`EventSubject`]: the NATS subject a generated event is bound to.

use fundamental::nats::Subject;
use tracing::{debug, instrument};

use super::ItemName;
use crate::CliError;

/// The subject a generated event is published on: `--subject` as given, or `events.<snake>`,
/// validated as `#[derive(Message)]` validates a static subject, so the file it is written into
/// compiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EventSubject {
    subject: Subject,
}

impl EventSubject {
    /// The subject of the event `name`: `flag` when given, else `events.<snake>`; which one is
    /// logged.
    ///
    /// # Errors
    /// [`CliError::InvalidEventSubject`] for a `flag` that is empty, has a leading, trailing or
    /// doubled dot, holds a wildcard, or holds a character outside `[A-Za-z0-9._-]`.
    #[instrument(level = "debug", skip(name), fields(name = name.snake()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn resolve(flag: Option<&str>, name: &ItemName) -> Result<Self, CliError> {
        let value = flag.map_or_else(|| format!("events.{}", name.snake()), str::to_owned);
        debug!(flagged = flag.is_some(), subject = %value, "chose the event's subject");
        let subject = Subject::new(value.clone())
            .map_err(|source| CliError::InvalidEventSubject { value, source })?;
        Ok(Self { subject })
    }

    /// The subject, as `#[subject = "…"]` names it.
    pub(crate) fn as_str(&self) -> &str {
        self.subject.as_str()
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;
    use fundamental::nats::NatsError;

    use super::*;

    fn placed() -> ItemName {
        ItemName::parse("order_placed").unwrap()
    }

    #[test]
    fn without_a_flag_the_subject_is_the_name_under_events() {
        let subject = EventSubject::resolve(None, &placed()).unwrap();
        assert_eq!(subject.as_str(), "events.order_placed");
    }

    #[test]
    fn a_flag_is_taken_as_written() {
        let subject = EventSubject::resolve(Some("shop.orders.placed"), &placed()).unwrap();
        assert_eq!(subject.as_str(), "shop.orders.placed");
    }

    #[test]
    fn a_wildcard_is_refused_with_its_value_and_why() {
        let error = EventSubject::resolve(Some("shop.*"), &placed()).expect_err("a wildcard");
        assert!(
            matches!(&error, CliError::InvalidEventSubject { value, .. } if value == "shop.*"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_096");
        assert_eq!(error.http_status_code(), 400);
        assert!(error.to_string().contains("shop.*"), "{error}");
    }

    /// Asserts `flag` is refused as [`CliError::InvalidEventSubject`] naming it, with the
    /// contract's code and status, and the messaging layer's invalid-subject error as its source.
    fn assert_refused(flag: &str) {
        let error = EventSubject::resolve(Some(flag), &placed()).expect_err(flag);
        assert!(
            matches!(
                &error,
                CliError::InvalidEventSubject {
                    value,
                    source: NatsError::InvalidSubject { subject, .. },
                } if value == flag && subject == flag
            ),
            "{flag:?}: {error:?}"
        );
        assert_eq!(error.error_code(), "CLI_096", "{flag:?}");
        assert_eq!(error.http_status_code(), 400, "{flag:?}");
    }

    #[test]
    fn an_empty_subject_is_refused() {
        assert_refused("");
    }

    #[test]
    fn a_doubled_dot_is_refused() {
        assert_refused("shop..placed");
    }

    #[test]
    fn a_leading_dot_is_refused() {
        assert_refused(".shop.placed");
    }

    #[test]
    fn a_trailing_dot_is_refused() {
        assert_refused("shop.placed.");
    }

    #[test]
    fn a_character_outside_the_subject_alphabet_is_refused() {
        assert_refused("shop placed");
    }

    #[test]
    fn the_refusal_keeps_the_messaging_error_as_its_source() {
        use std::error::Error as _;
        let error = EventSubject::resolve(Some("shop placed"), &placed()).expect_err("a space");
        let source = error.source().expect("a source");
        assert!(
            matches!(
                source.downcast_ref::<NatsError>(),
                Some(NatsError::InvalidSubject { .. })
            ),
            "{source:?}"
        );
    }
}
