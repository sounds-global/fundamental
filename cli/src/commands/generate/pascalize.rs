//! [`pascalize`]: the type name a generated action, slice or projection takes from its snake-case
//! name, as [`ItemName`](super::ItemName) derives it.

/// `snake` in PascalCase: each segment between underscores capitalised, the underscores dropped.
pub(crate) fn pascalize(snake: &str) -> String {
    snake
        .split('_')
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            let mut chars = segment.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_word_is_capitalised() {
        assert_eq!(pascalize("greet"), "Greet");
    }

    #[test]
    fn each_word_is_capitalised_and_the_underscores_dropped() {
        assert_eq!(pascalize("create_user"), "CreateUser");
    }

    #[test]
    fn single_letter_words_are_each_capitalised() {
        assert_eq!(pascalize("a_b_c"), "ABC");
    }

    #[test]
    fn empty_segments_are_skipped() {
        assert_eq!(pascalize("_my__channel_"), "MyChannel");
    }
}
