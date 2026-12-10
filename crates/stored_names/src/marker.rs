//! The marker type a function macro names after its function.

/// The name of the marker type of `function`: its words, each capitalised and joined at the
/// underscores, so `summarize_channel` is `SummarizeChannel`.
#[must_use]
pub fn marker_name(function: &str) -> String {
    function
        .split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = word.chars();
            match letters.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + letters.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_word_is_capitalised() {
        assert_eq!(marker_name("mine"), "Mine");
    }

    #[test]
    fn words_are_joined_at_their_underscores() {
        assert_eq!(marker_name("summarize_channel"), "SummarizeChannel");
        assert_eq!(marker_name("lapse_hold"), "LapseHold");
    }

    #[test]
    fn leading_and_doubled_underscores_are_dropped() {
        assert_eq!(marker_name("_my__channel"), "MyChannel");
    }
}
