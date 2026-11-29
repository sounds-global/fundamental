//! [`ItemName`]: the validated name of a generated action, slice or projection, in both the
//! forms the generated code takes.

use tracing::instrument;

use super::{ModelName, pascalize};
use crate::CliError;

/// The name of a generated item: the `snake_case` form its file, function and table take, and
/// the `PascalCase` form its types take, always derived from the same validated name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ItemName {
    snake: String,
    pascal: String,
}

impl ItemName {
    /// The item `value` names, validated as a model name is: `summary`, `CreateUser`.
    ///
    /// # Errors
    /// [`CliError::InvalidModelName`] unless `value` is an ASCII letter then letters, digits and
    /// underscores.
    #[instrument(level = "debug", err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn parse(value: &str) -> Result<Self, CliError> {
        let snake = ModelName::parse(value)?.snake().to_owned();
        let pascal = pascalize(&snake);
        Ok(Self { snake, pascal })
    }

    /// The `snake_case` form: `create_user`.
    pub(crate) fn snake(&self) -> &str {
        &self.snake
    }

    /// The `PascalCase` form: `CreateUser`.
    pub(crate) fn pascal(&self) -> &str {
        &self.pascal
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;
    use crate::helpers::logged;

    #[test]
    fn a_snake_name_gives_both_forms() {
        let name = ItemName::parse("create_user").unwrap();
        assert_eq!(name.snake(), "create_user");
        assert_eq!(name.pascal(), "CreateUser");
    }

    #[test]
    fn a_pascal_name_gives_both_forms() {
        let name = ItemName::parse("HTTPServer").unwrap();
        assert_eq!(name.snake(), "http_server");
        assert_eq!(name.pascal(), "HttpServer");
    }

    #[test]
    fn an_invalid_name_is_refused_as_a_model_name_is() {
        let error = ItemName::parse("Bad-Name").expect_err("hyphen");
        assert!(matches!(error, CliError::InvalidModelName { .. }));
        assert_eq!(error.error_code(), "CLI_012");
        assert_eq!(error.http_status_code(), 400);
    }

    #[test]
    fn the_refused_value_is_recorded_on_the_span() {
        let (result, logs) = logged(|| ItemName::parse("Bad-Name"));
        result.expect_err("hyphen");
        assert!(
            logs.contains("parse") && logs.contains("value=\"Bad-Name\""),
            "{logs}"
        );
    }
}
