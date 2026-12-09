//! The marker type a function macro emits for its function.

use quote::format_ident;
use syn::Ident;

/// The marker type's name: `function`'s own in `PascalCase`; name the function apart from your
/// models.
pub(crate) fn marker_name(function: &Ident) -> Ident {
    format_ident!(
        "{}",
        fundamental_stored_names::marker_name(&function.to_string())
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use proc_macro2::Span;

    fn marker(function: &str) -> String {
        marker_name(&Ident::new(function, Span::call_site())).to_string()
    }

    #[test]
    fn the_marker_is_an_identifier_named_after_the_function() {
        assert_eq!(marker("summarize_channel"), "SummarizeChannel");
    }
}
