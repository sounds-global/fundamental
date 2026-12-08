//! The marker type a function macro emits for its function.

use quote::format_ident;
use syn::Ident;

use crate::derives::case::to_pascal_case;

/// The marker type's name: `function`'s own in `PascalCase`; name the function apart from your
/// models.
pub(crate) fn marker_name(function: &Ident) -> Ident {
    format_ident!("{}", to_pascal_case(&function.to_string()))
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
