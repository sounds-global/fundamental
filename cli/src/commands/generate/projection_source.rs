//! [`ProjectionSource`]: a source model of a generated projection, by its path in the domain crate.

use tracing::instrument;

use super::is_rust_identifier;
use crate::CliError;

/// A model whose changes recompute a projection, named by its path in the domain crate, so the
/// generated `sources(..)` names it the same way from any module: `crate::slices::MineRow`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProjectionSource {
    path: String,
}

impl ProjectionSource {
    /// The source `value` names: a path in the domain crate such as `slices::MineRow`, or a type
    /// the crate root re-exports such as `Message`. A leading `crate::` is taken as written.
    ///
    /// # Errors
    /// [`CliError::InvalidProjectionSource`] for an empty value or a segment that is no Rust
    /// identifier.
    #[instrument(level = "debug", err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn parse(value: &str) -> Result<Self, CliError> {
        let trimmed = value.trim();
        let path = trimmed.strip_prefix("crate::").unwrap_or(trimmed);
        if path.is_empty() {
            return Err(invalid(value, "it names no model"));
        }
        if let Some(segment) = path
            .split("::")
            .find(|segment| !is_rust_identifier(segment))
        {
            let reason = if segment.is_empty() {
                "it has an empty segment".to_owned()
            } else {
                format!("`{segment}` is not a Rust identifier")
            };
            return Err(invalid(value, &reason));
        }
        Ok(Self {
            path: format!("crate::{path}"),
        })
    }

    /// The path the generated file names the model by: `crate::slices::MineRow`.
    pub(crate) fn path(&self) -> &str {
        &self.path
    }
}

/// The refusal of `value` for `reason`.
fn invalid(value: &str, reason: &str) -> CliError {
    CliError::InvalidProjectionSource {
        value: value.to_owned(),
        reason: reason.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;
    use crate::helpers::logged;

    fn reason_for(value: &str) -> String {
        match ProjectionSource::parse(value) {
            Err(CliError::InvalidProjectionSource {
                value: named,
                reason,
            }) => {
                assert_eq!(named, value);
                reason
            }
            other => panic!("expected InvalidProjectionSource: {other:?}"),
        }
    }

    #[test]
    fn a_module_path_is_named_from_the_crate_root() {
        let source = ProjectionSource::parse("slices::MineRow").unwrap();
        assert_eq!(source.path(), "crate::slices::MineRow");
    }

    #[test]
    fn a_bare_type_is_named_as_the_crate_root_re_exports_it() {
        let source = ProjectionSource::parse("Message").unwrap();
        assert_eq!(source.path(), "crate::Message");
    }

    #[test]
    fn a_leading_crate_is_not_doubled() {
        let source = ProjectionSource::parse(" crate::models::message::Message ").unwrap();
        assert_eq!(source.path(), "crate::models::message::Message");
    }

    #[test]
    fn an_empty_source_is_refused() {
        assert_eq!(reason_for(""), "it names no model");
    }

    #[test]
    fn a_leading_crate_alone_names_no_model() {
        assert_eq!(reason_for("crate::"), "it names no model");
    }

    #[test]
    fn a_segment_that_is_an_underscore_alone_is_refused() {
        assert_eq!(reason_for("slices::_"), "`_` is not a Rust identifier");
    }

    #[test]
    fn the_refused_value_is_recorded_on_the_span() {
        let (result, logs) = logged(|| ProjectionSource::parse("slices::Mine-Row"));
        result.expect_err("no path");
        assert!(
            logs.contains("parse") && logs.contains("value=\"slices::Mine-Row\""),
            "{logs}"
        );
    }

    #[test]
    fn a_source_with_an_empty_segment_is_refused() {
        assert_eq!(reason_for("slices::::MineRow"), "it has an empty segment");
    }

    #[test]
    fn a_source_that_is_no_path_is_refused_naming_the_segment() {
        assert_eq!(
            reason_for("slices::Mine-Row"),
            "`Mine-Row` is not a Rust identifier"
        );
    }

    #[test]
    fn the_refusal_carries_its_code_and_status() {
        let error = ProjectionSource::parse("9lives").expect_err("starts with a digit");
        assert_eq!(error.error_code(), "CLI_095");
        assert_eq!(error.http_status_code(), 400);
    }
}
