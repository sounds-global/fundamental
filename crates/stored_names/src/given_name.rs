//! What name an attribute gives its declaration: one table of cases, read by the tests of both
//! the macros' attribute parsers and the CLI's reader, so the two cannot drift apart.

use syn::Attribute;
use syn::parse::Parser as _;

use super::StoredNameKind;

/// One attribute as written on a function, and the stored name it gives, when it gives one.
#[derive(Debug, Clone, Copy)]
pub struct GivenNameCase {
    /// The kind of declaration the attribute is.
    pub kind: StoredNameKind,
    /// The attribute, as written: `#[slice(Animal, "mine")]`.
    pub attribute: &'static str,
    /// The name it gives; none when the function's own is used.
    pub given: Option<&'static str>,
}

impl GivenNameCase {
    /// The attribute parsed; none when [`attribute`](Self::attribute) is not exactly one outer
    /// attribute.
    #[must_use]
    pub fn parsed(&self) -> Option<Attribute> {
        let mut attributes = Attribute::parse_outer.parse_str(self.attribute).ok()?;
        match (attributes.pop(), attributes.is_empty()) {
            (Some(attribute), true) => Some(attribute),
            _ => None,
        }
    }
}

const fn case(
    kind: StoredNameKind,
    attribute: &'static str,
    given: Option<&'static str>,
) -> GivenNameCase {
    GivenNameCase {
        kind,
        attribute,
        given,
    }
}

/// How `#[job]`, `#[slice]` and `#[projection]` take a name, as cases: the macros' attribute
/// parsers and `fun`'s reader of sources both must find the name each case lists.
pub const GIVEN_NAME_CASES: &[GivenNameCase] = &[
    case(StoredNameKind::Job, "#[job]", None),
    case(
        StoredNameKind::Job,
        "#[job(name = \"hold.lapse\")]",
        Some("hold.lapse"),
    ),
    case(
        StoredNameKind::Job,
        "#[job(isolation = Serializable)]",
        None,
    ),
    case(
        StoredNameKind::Job,
        "#[job(name = \"hold.lapse\", isolation = Serializable)]",
        Some("hold.lapse"),
    ),
    case(
        StoredNameKind::Job,
        "#[job(isolation = Serializable, name = \"hold.lapse\")]",
        Some("hold.lapse"),
    ),
    case(StoredNameKind::Slice, "#[slice(Animal)]", None),
    case(StoredNameKind::Slice, "#[slice(Animal,)]", None),
    case(
        StoredNameKind::Slice,
        "#[slice(Animal, \"mine\")]",
        Some("mine"),
    ),
    case(
        StoredNameKind::Slice,
        "#[slice(Animal, \"mine\",)]",
        Some("mine"),
    ),
    case(
        StoredNameKind::Slice,
        "#[slice(Animal, name = \"mine\")]",
        Some("mine"),
    ),
    case(
        StoredNameKind::Slice,
        "#[slice(domain::Animal, name = \"mine\",)]",
        Some("mine"),
    ),
    case(
        StoredNameKind::Projection,
        "#[projection(ChannelSummary, sources(Message))]",
        None,
    ),
    case(
        StoredNameKind::Projection,
        "#[projection(ChannelSummary, sources(Message, Reaction), \"summary\")]",
        Some("summary"),
    ),
    case(
        StoredNameKind::Projection,
        "#[projection(ChannelSummary, sources(Message), name = \"summary\")]",
        Some("summary"),
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_case_is_one_attribute_of_its_kind() {
        for case in GIVEN_NAME_CASES {
            let attribute = case.parsed().expect("one attribute");
            let word = attribute
                .path()
                .get_ident()
                .map(ToString::to_string)
                .unwrap_or_default();
            assert_eq!(word, case.kind.word(), "{}", case.attribute);
        }
    }

    #[test]
    fn every_kind_has_a_case_with_a_name_and_one_without() {
        for kind in StoredNameKind::ALL {
            let of_kind = || {
                GIVEN_NAME_CASES
                    .iter()
                    .filter(move |case| case.kind == kind)
            };
            assert!(of_kind().any(|case| case.given.is_some()), "{kind}");
            assert!(of_kind().any(|case| case.given.is_none()), "{kind}");
        }
    }
}
