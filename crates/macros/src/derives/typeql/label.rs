//! TypeQL labels for Rust names: kebab case, checked against what TypeQL takes.

use fundamental_core::model::typeql::check_label;
use proc_macro2::Span;

use crate::derives::case::to_snake_case;

/// A Rust type or field name as a TypeQL label: `BlogPost` and `created_at` become `blog-post`
/// and `created-at`.
pub(super) fn to_kebab_case(name: &str) -> String {
    to_snake_case(name).replace('_', "-")
}

/// Refuses, at `span`, a `label` TypeQL would not take.
pub(super) fn checked_label(label: &str, span: Span) -> syn::Result<()> {
    check_label(label).map_err(|refusal| {
        syn::Error::new(
            span,
            format!("`{label}` cannot be a TypeQL label: {refusal}; name it with `name = \"…\"`"),
        )
    })
}

/// The label of the type the struct `name` declares: the one `given`, or its name in kebab
/// case, once TypeQL takes it.
pub(super) fn type_label(name: &syn::Ident, given: Option<&syn::LitStr>) -> syn::Result<String> {
    let (label, span) = match given {
        Some(given) => (given.value(), given.span()),
        None => (to_kebab_case(&name.to_string()), name.span()),
    };
    checked_label(&label, span)?;
    Ok(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rust_name_is_written_in_kebab_case() {
        assert_eq!(to_kebab_case("BlogPost"), "blog-post");
        assert_eq!(to_kebab_case("created_at"), "created-at");
        assert_eq!(to_kebab_case("Person"), "person");
    }

    #[test]
    fn a_reserved_word_is_refused_with_the_way_out() {
        let refused = checked_label("match", Span::call_site()).expect_err("reserved");
        let message = refused.to_string();
        assert!(
            message.contains("`match` cannot be a TypeQL label"),
            "{message}"
        );
        assert!(message.contains("name = "), "{message}");
    }

    #[test]
    fn a_kebab_label_is_taken() {
        assert!(checked_label("blog-post", Span::call_site()).is_ok());
    }
}
