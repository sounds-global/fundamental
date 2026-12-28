use crate::SearchError;

/// The words someone searches for, as they typed them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchWords(String);

impl SearchWords {
    /// The most bytes of text a search takes.
    pub const MAX_LEN: usize = 512;

    /// Takes the text of a search box; any text within the limit is allowed.
    ///
    /// # Errors
    ///
    /// [`SearchError::WordsTooLong`] over [`MAX_LEN`](Self::MAX_LEN), so no engine is asked.
    pub fn new(text: impl Into<String>) -> Result<Self, SearchError> {
        let text = text.into();
        if text.len() > Self::MAX_LEN {
            return Err(SearchError::WordsTooLong {
                max: Self::MAX_LEN,
                actual: text.len(),
            });
        }
        Ok(Self(text))
    }

    /// Its words in order: the runs of letters and digits, with everything between them left out.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        words_in(&self.0).map(|(_, word)| word)
    }
}

/// The words of `text`, each with the byte it starts at.
// shortcut: a script written without spaces is one word, until an app needs it segmented.
pub(crate) fn words_in(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let between = |c: char| !c.is_alphanumeric();
    text.split_inclusive(between)
        .scan(0, move |next, piece| {
            let start = *next;
            *next += piece.len();
            Some((start, piece.trim_end_matches(between)))
        })
        .filter(|(_, word)| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{SearchWords, words_in};
    use crate::SearchError;

    #[test]
    fn words_over_the_limit_are_refused() {
        assert!(SearchWords::new("a".repeat(SearchWords::MAX_LEN)).is_ok());
        let refused = SearchWords::new("a".repeat(SearchWords::MAX_LEN + 1));
        assert!(
            matches!(
                refused,
                Err(SearchError::WordsTooLong {
                    max: 512,
                    actual: 513
                })
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn syntax_and_control_characters_only_separate_words() {
        let words = SearchWords::new("\"red car\" -blue tenant = 'b'\0\u{7}end").expect("words");
        let words: Vec<&str> = words.iter().collect();
        assert_eq!(words, ["red", "car", "blue", "tenant", "b", "end"]);
    }

    #[test]
    fn text_without_a_letter_or_digit_has_no_words() {
        for text in ["", "  ", "\"-?\""] {
            assert_eq!(SearchWords::new(text).expect("words").iter().count(), 0);
        }
    }

    #[test]
    fn a_word_is_found_with_the_byte_it_starts_at() {
        let words: Vec<_> = words_in("Über, rote 2").collect();
        assert_eq!(words, [(0, "Über"), (7, "rote"), (12, "2")]);
    }
}
