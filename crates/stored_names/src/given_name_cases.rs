//! The table of attributes and the names they give.

use super::{GivenNameCase, StoredNameKind};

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
