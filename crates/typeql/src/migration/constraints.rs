//! [`Constraints`]: the value constraints of an attribute type or of one ownership.

use fundamental_core::model::typeql::{RegexLiteral, SealedField, StringLiteral, ValueConstraint};

use super::dialect::Dialect;

/// The value constraints in force at one place, at most one of each category, as TypeDB
/// holds them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Constraints {
    /// The `@regex` pattern, as the regex engine reads it.
    pub(crate) regex: Option<String>,
    /// The `@values` literals, each in the one spelling [`Dialect::literal`] gives it.
    pub(crate) values: Option<Vec<String>>,
    /// The `@range` bounds, each a literal spelled as a value is; a missing one is open.
    pub(crate) range: Option<(Option<String>, Option<String>)>,
}

impl Constraints {
    /// The constraints a model declares.
    ///
    /// Refused, by what is wrong as it follows the name of what declares them, when one
    /// category is declared twice (TypeDB holds one annotation of each), the literal of a
    /// `@regex` cannot hold the pattern, a literal of a `@values` or a `@range` is one
    /// TypeDB does not take or a string it cannot print back, or a `@values` lists one
    /// value in two spellings.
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
        constraints.printable()?;
        let constraints = constraints.read(Dialect::Written);
        constraints.distinct()?;
        Ok(constraints)
    }

    /// Refuses a `@values` that lists one value twice, as two spellings of it do: TypeDB
    /// holds each value once, and would refuse the list where it is defined.
    fn distinct(&self) -> Result<(), String> {
        let values = self.values.as_deref().unwrap_or_default();
        let twice = values
            .iter()
            .enumerate()
            .find(|(at, value)| values.iter().skip(at + 1).any(|other| other == *value));
        match twice {
            Some((_, value)) => Err(format!(
                "declares the value {value} twice in its `@values`: two spellings of one \
                 value are one value to TypeDB"
            )),
            None => Ok(()),
        }
    }

    /// The same constraints with each literal of `dialect` text in the one spelling a model
    /// holds.
    pub(crate) fn read(mut self, dialect: Dialect) -> Self {
        for literal in self.literals_mut() {
            *literal = dialect.literal(literal);
        }
        self
    }

    /// Every literal of the `@values` and the `@range`.
    fn literals_mut(&mut self) -> impl Iterator<Item = &mut String> {
        let values = self.values.iter_mut().flatten();
        let bounds = self
            .range
            .iter_mut()
            .flat_map(|(from, to)| from.iter_mut().chain(to.iter_mut()));
        values.chain(bounds)
    }

    /// Refuses a literal, as the developer wrote it, that TypeDB does not take as a value,
    /// and a string it would print as text it cannot read back.
    fn printable(&mut self) -> Result<(), String> {
        for literal in self.literals_mut() {
            if Dialect::Written.read(literal).is_none() {
                return Err(format!(
                    "declares the value {literal}, which TypeDB does not take: it is no \
                     literal, or it names a value there is none of"
                ));
            }
            if let Some(Some(value)) = Dialect::Written.string(literal) {
                StringLiteral::check(&value)
                    .map_err(|refusal| format!("declares the value {literal}: {refusal}"))?;
            }
        }
        Ok(())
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
    fn a_declared_literal_is_held_as_the_server_prints_it() {
        let constraints = Constraints::of(&[
            ValueConstraint::Values(&["'draft'", r#""a\\b""#, "1e3"]),
            ValueConstraint::Range {
                from: Some("0.50"),
                to: None,
            },
        ])
        .expect("read");
        assert_eq!(
            constraints.written(),
            r#" @values("draft", "a\\b", 1000.0) @range(0.5..)"#
        );
        let printed = Constraints {
            values: Some(vec![r#""a\b""#.to_owned(), "1000.0".to_owned()]),
            ..Constraints::default()
        };
        assert_eq!(
            printed.read(Dialect::Printed).values,
            Some(vec![r#""a\\b""#.to_owned(), "1000.0".to_owned()])
        );
    }

    #[test]
    fn a_string_typedb_cannot_print_back_is_refused_with_the_reason() {
        let before_a_quote = [ValueConstraint::Values(&[r#""a\\\"b""#])];
        let refused = Constraints::of(&before_a_quote).expect_err("refused");
        assert!(
            refused.starts_with(r#"declares the value "a\\\"b": "#),
            "{refused}"
        );
        assert!(refused.contains("before a double quote"), "{refused}");
        let at_the_end = [ValueConstraint::Range {
            from: None,
            to: Some(r#""z\\""#),
        }];
        let refused = Constraints::of(&at_the_end).expect_err("refused");
        assert!(refused.contains("cannot end in one backslash"), "{refused}");
        // Two backslashes are read back as two.
        let even = [ValueConstraint::Values(&[r#""a\\\\\"b""#, r#""z\\\\""#])];
        assert!(Constraints::of(&even).is_ok());
    }

    #[test]
    fn a_literal_typedb_does_not_take_is_refused() {
        for literal in [
            "2024-02-30",
            "1.",
            "PT1.0000000001S",
            "2024-01-02T03:04:05+01",
        ] {
            let values: &'static [&'static str] = Box::leak(Box::new([literal]));
            let refused = Constraints::of(&[ValueConstraint::Values(values)]).expect_err(literal);
            assert!(refused.contains("which TypeDB does not take"), "{refused}");
        }
    }

    #[test]
    fn two_spellings_of_one_value_in_a_list_are_refused() {
        let twice = [ValueConstraint::Values(&["0.1", "1e3", "0.10"])];
        let refused = Constraints::of(&twice).expect_err("refused");
        assert!(
            refused.starts_with("declares the value 0.1 twice in its `@values`"),
            "{refused}"
        );
        let apart = [ValueConstraint::Values(&["PT1H", "PT61M", "1", "1.0"])];
        assert!(Constraints::of(&apart).is_ok());
    }

    #[test]
    fn no_constraint_writes_nothing() {
        let none = Constraints::of(&[]).expect("none");
        assert!(none.is_empty());
        assert_eq!(none.written(), "");
    }
}
