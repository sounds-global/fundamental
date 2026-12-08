//! The marker type a function macro emits for its function.

use quote::format_ident;
use syn::Ident;

/// The marker type's name: `function`'s own in `PascalCase`; name the function apart from your
/// models.
pub(crate) fn marker_name(function: &Ident) -> Ident {
    format_ident!("{}", pascal_case(&function.to_string()))
}

fn pascal_case(snake: &str) -> String {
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
    use proc_macro2::Span;

    fn marker(function: &str) -> String {
        marker_name(&Ident::new(function, Span::call_site())).to_string()
    }

    #[test]
    fn one_word_is_capitalised() {
        assert_eq!(marker("mine"), "Mine");
    }

    #[test]
    fn words_are_joined_at_their_underscores() {
        assert_eq!(marker("summarize_channel"), "SummarizeChannel");
    }

    #[test]
    fn leading_and_doubled_underscores_are_dropped() {
        assert_eq!(marker("_my__channel"), "MyChannel");
    }
}
