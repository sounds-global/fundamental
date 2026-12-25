//! [`Constraints`]: the value constraints of an attribute type or of one ownership.

use fundamental_core::model::typeql::{RegexLiteral, SealedField, ValueConstraint};

/// The value constraints in force at one place, at most one of each category, as TypeDB
/// holds them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Constraints {
    /// The `@regex` pattern, as the regex engine reads it.
    pub(crate) regex: Option<String>,
    /// The `@values` literals, each as TypeQL writes it.
    pub(crate) values: Option<Vec<String>>,
    /// The `@range` bounds, each a TypeQL literal; a missing one is open.
    pub(crate) range: Option<(Option<String>, Option<String>)>,
}

impl Constraints {
    /// The constraints a model declares.
    ///
    /// Refused, by what is wrong as it follows the name of what declares them, when one
    /// category is declared twice (TypeDB holds one annotation of each) or the literal of a
    /// `@regex` cannot hold the pattern.
    pub(crate) fn of(declared: &[ValueConstraint]) -> Result<Self, String> {
        let mut constraints = Self::default();
        for constraint in declared {
            let (category, taken) = match constraint {
                ValueConstraint::Regex(pattern) => (
                    "@regex",
                    constraints.regex.replace((*pattern).to_owned()).is_some(),
                ),
                ValueConstraint::Values(values) => {
                    let values = values.iter().map(|value| (*value).to_owned()).collect();
                    ("@values", constraints.values.replace(values).is_some())
                }
                ValueConstraint::Range { from, to } => {
                    let range = (from.map(str::to_owned), to.map(str::to_owned));
                    ("@range", constraints.range.replace(range).is_some())
                }
                _ => ("a constraint this version does not know", true),
            };
            if taken {
                return Err(format!("declares {category} twice"));
            }
        }
        if let Some(Err(refusal)) = constraints.regex.as_deref().map(RegexLiteral::check) {
            return Err(format!(
                "declares a `@regex` that cannot be written: {refusal}"
            ));
        }
        Ok(constraints)
    }

    /// Each category's name and its annotation as TypeQL writes it, `None` where there is none,
    /// in the order they are written.
    pub(crate) fn annotations(&self) -> [(&'static str, Option<String>); 3] {
        let regex = self
            .regex
            .as_deref()
            .map(|pattern| format!("@regex({})", RegexLiteral(pattern)));
        let values = self
            .values
            .as_ref()
            .map(|values| format!("@values({})", values.join(", ")));
        let range = self.range.as_ref().map(|(from, to)| {
            format!(
                "@range({}..{})",
                from.as_deref().unwrap_or(""),
                to.as_deref().unwrap_or("")
            )
        });
        [("@regex", regex), ("@values", values), ("@range", range)]
    }

    /// Every annotation there is, each after a space, as a declaration lists them.
    pub(crate) fn written(&self) -> String {
        self.annotations()
            .into_iter()
            .filter_map(|(_, annotation)| annotation)
            .fold(String::new(), |written, annotation| {
                written + " " + &annotation
            })
    }

    /// Whether these are the constraints of an encrypted field's attribute type: its values
    /// are held to be ciphertext envelopes ([`SealedField::MARKER`]).
    pub(crate) fn seals(&self) -> bool {
        self.regex.as_deref() == Some(SealedField::ENVELOPE)
    }

    /// Whether there is no constraint.
    pub(crate) const fn is_empty(&self) -> bool {
        self.regex.is_none() && self.values.is_none() && self.range.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_category_is_written_as_typeql_writes_it() {
        let constraints = Constraints::of(&[
            ValueConstraint::Range {
                from: Some("0"),
                to: None,
            },
            ValueConstraint::Regex(r"^\d+$"),
            ValueConstraint::Values(&["1", "2"]),
        ])
        .expect("one of each");
        assert_eq!(
            constraints.written(),
            r#" @regex("^\d+$") @values(1, 2) @range(0..)"#
        );
        assert!(!constraints.is_empty());
    }

    #[test]
    fn a_category_declared_twice_is_refused_by_its_name() {
        let twice = [ValueConstraint::Regex("a"), ValueConstraint::Regex("b")];
        assert_eq!(
            Constraints::of(&twice),
            Err("declares @regex twice".to_owned())
        );
    }

    #[test]
    fn a_regex_its_literal_cannot_hold_is_refused_with_the_reason() {
        let escaped = [ValueConstraint::Regex(r#"^\"a\"$"#)];
        let refused = Constraints::of(&escaped).expect_err("refused");
        assert!(
            refused.starts_with("declares a `@regex` that cannot be written: "),
            "{refused}"
        );
        assert!(refused.contains("Write the quote bare"), "{refused}");
        assert!(Constraints::of(&[ValueConstraint::Regex("")]).is_err());
    }

    #[test]
    fn no_constraint_writes_nothing() {
        let none = Constraints::of(&[]).expect("none");
        assert!(none.is_empty());
        assert_eq!(none.written(), "");
    }
}
