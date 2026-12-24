//! [`check_label`]: whether a name can be a TypeQL type label.

use super::LabelRefusal;

/// The words TypeQL 3.15 reserves, and its value type names, which win over a label where a
/// value type may stand.
const RESERVED: &[&str] = &[
    "alias",
    "as",
    "asc",
    "attribute",
    "boolean",
    "date",
    "datetime",
    "datetime-tz",
    "decimal",
    "define",
    "delete",
    "desc",
    "double",
    "duration",
    "end",
    "entity",
    "false",
    "fetch",
    "first",
    "from",
    "fun",
    "given",
    "has",
    "iid",
    "in",
    "insert",
    "integer",
    "is",
    "isa",
    "last",
    "links",
    "match",
    "not",
    "of",
    "or",
    "owns",
    "plays",
    "put",
    "redefine",
    "relates",
    "relation",
    "return",
    "role",
    "string",
    "struct",
    "sub",
    "true",
    "try",
    "undefine",
    "update",
    "with",
];

/// Checks that `label` can name an entity, relation, attribute or role type in TypeQL.
///
/// Stricter than the grammar in two ways. The grammar also takes letters outside ASCII: a
/// label here starts with an ASCII letter or `_` and goes on with ASCII letters, digits, `_`
/// and `-`, so what is accepted reads the same in every tool. And the grammar takes a reserved
/// word where a `define` declares a type, which this refuses, so no label is one a query
/// cannot name. Labels are case-sensitive.
///
/// # Errors
///
/// A [`LabelRefusal`] naming the first thing wrong with `label`.
pub fn check_label(label: &str) -> Result<(), LabelRefusal> {
    let mut characters = label.chars();
    let Some(first) = characters.next() else {
        return Err(LabelRefusal::Empty);
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err(LabelRefusal::StartsWith(first));
    }
    if let Some(stray) = characters.find(|c| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-')))
    {
        return Err(LabelRefusal::Holds(stray));
    }
    if RESERVED.binary_search(&label).is_ok() {
        return Err(LabelRefusal::Reserved);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kebab_or_snake_name_is_a_label() {
        for label in ["person", "person-name", "blog_post", "_private", "name123"] {
            assert_eq!(check_label(label), Ok(()), "{label}");
        }
    }

    #[test]
    fn an_empty_name_is_refused() {
        assert_eq!(check_label(""), Err(LabelRefusal::Empty));
    }

    #[test]
    fn a_digit_or_a_hyphen_cannot_start_a_label() {
        assert_eq!(check_label("0day"), Err(LabelRefusal::StartsWith('0')));
        assert_eq!(check_label("-name"), Err(LabelRefusal::StartsWith('-')));
    }

    #[test]
    fn a_dot_a_colon_or_a_space_cannot_be_in_a_label() {
        assert_eq!(check_label("person.name"), Err(LabelRefusal::Holds('.')));
        assert_eq!(check_label("person:name"), Err(LabelRefusal::Holds(':')));
        assert_eq!(check_label("has space"), Err(LabelRefusal::Holds(' ')));
    }

    #[test]
    fn a_letter_outside_ascii_is_refused() {
        assert_eq!(check_label("café"), Err(LabelRefusal::Holds('é')));
        assert_eq!(check_label("élan"), Err(LabelRefusal::StartsWith('é')));
    }

    #[test]
    fn a_reserved_word_or_a_value_type_is_refused() {
        for word in ["match", "entity", "string", "datetime-tz", "of"] {
            assert_eq!(check_label(word), Err(LabelRefusal::Reserved), "{word}");
        }
    }

    #[test]
    fn a_reserved_word_in_another_case_is_a_label() {
        assert_eq!(check_label("Match"), Ok(()));
    }

    /// `binary_search` needs the list in order.
    #[test]
    fn the_reserved_words_are_sorted() {
        assert!(RESERVED.is_sorted(), "{RESERVED:?}");
    }
}
