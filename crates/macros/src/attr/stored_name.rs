//! The name a `#[slice]` or `#[projection]` is stored under: the function's, unless one is given.

use syn::ext::IdentExt;
use syn::parse::ParseStream;
use syn::{Ident, LitStr, Token};

/// The longest stored name, as `fundamental_db::ident::is_stored_name` bounds it.
const MAX_LEN: usize = 64;

/// What a stored name is, for the error that refuses one.
const RULE: &str = "a stored name starts with a lowercase letter and holds at most 64 of \
                    `a-z`, `0-9`, `.`, `_` and `-`";

/// Parses the optional last argument, `"name"` or `name = "name"`, with the comma before it.
pub(crate) fn parse_trailing(input: ParseStream) -> syn::Result<Option<LitStr>> {
    if input.is_empty() {
        return Ok(None);
    }
    input.parse::<Token![,]>()?;
    if input.is_empty() {
        return Ok(None);
    }
    let name = if input.peek(LitStr) {
        input.parse::<LitStr>()?
    } else {
        let key: Ident = input.parse()?;
        if key != "name" {
            return Err(syn::Error::new_spanned(
                key,
                "expected a name, as in `\"mine\"` or `name = \"mine\"`",
            ));
        }
        input.parse::<Token![=]>()?;
        input.parse::<LitStr>()?
    };
    if input.peek(Token![,]) {
        input.parse::<Token![,]>()?;
    }
    Ok(Some(name))
}

/// The `given` name, or `function`'s own; refused unless it is a stored name.
///
/// `what` names the declaration in the error: `slice` or `projection`.
pub(crate) fn resolve(given: Option<&LitStr>, function: &Ident, what: &str) -> syn::Result<LitStr> {
    match given {
        Some(name) if is_stored_name(&name.value()) => Ok(name.clone()),
        Some(name) => Err(syn::Error::new_spanned(
            name,
            format!("`{}` is not a valid {what} name: {RULE}", name.value()),
        )),
        None => {
            let inferred = function.unraw().to_string();
            if is_stored_name(&inferred) {
                Ok(LitStr::new(&inferred, function.span()))
            } else {
                Err(syn::Error::new_spanned(
                    function,
                    format!(
                        "the function's name `{inferred}` is not a valid {what} name: {RULE}; \
                         give the {what} one with `name = \"…\"`"
                    ),
                ))
            }
        }
    }
}

/// The stored-name pattern `[a-z][a-z0-9._-]{0,63}`, kept equal to `fundamental_db`'s, which
/// this crate cannot depend on.
fn is_stored_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= MAX_LEN
        && bytes.next().is_some_and(|first| first.is_ascii_lowercase())
        && bytes.all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proc_macro2::Span;
    use syn::parse::Parser;

    fn trailing(tokens: proc_macro2::TokenStream) -> syn::Result<Option<String>> {
        parse_trailing
            .parse2(tokens)
            .map(|name| name.map(|name| name.value()))
    }

    fn resolved(given: Option<&str>, function: &str) -> Result<String, String> {
        let given = given.map(|name| LitStr::new(name, Span::call_site()));
        resolve(
            given.as_ref(),
            &Ident::new(function, Span::call_site()),
            "slice",
        )
        .map(|name| name.value())
        .map_err(|err| err.to_string())
    }

    #[test]
    fn the_last_argument_is_a_literal_or_a_name_key_or_absent() {
        assert_eq!(trailing(quote::quote!()).expect("parses"), None);
        assert_eq!(trailing(quote::quote!(,)).expect("parses"), None);
        assert_eq!(
            trailing(quote::quote!(, "mine"))
                .expect("parses")
                .as_deref(),
            Some("mine")
        );
        assert_eq!(
            trailing(quote::quote!(, name = "mine",))
                .expect("parses")
                .as_deref(),
            Some("mine")
        );
    }

    #[test]
    fn another_key_is_refused_with_the_two_forms() {
        let err = trailing(quote::quote!(, was = "mine")).expect_err("only `name`");
        assert!(err.to_string().contains("`name = \"mine\"`"), "{err}");
    }

    #[test]
    fn the_functions_name_is_used_unless_one_is_given() {
        assert_eq!(resolved(None, "mine"), Ok("mine".to_string()));
        assert_eq!(resolved(Some("kept"), "mine"), Ok("kept".to_string()));
    }

    #[test]
    fn a_raw_identifier_gives_its_name_without_the_prefix() {
        let function = Ident::new_raw("type", Span::call_site());
        let name = resolve(None, &function, "slice").expect("a stored name");
        assert_eq!(name.value(), "type");
    }

    #[test]
    fn a_name_that_is_not_a_stored_name_is_refused_saying_why() {
        let given = resolved(Some("Mine"), "mine").expect_err("an uppercase letter");
        assert!(
            given.contains("`Mine` is not a valid slice name"),
            "{given}"
        );
        assert!(given.contains("starts with a lowercase letter"), "{given}");

        let inferred = resolved(None, "_mine").expect_err("a leading underscore");
        assert!(
            inferred.contains("the function's name `_mine`"),
            "{inferred}"
        );
        assert!(inferred.contains("`name = \"…\"`"), "{inferred}");
    }

    #[test]
    fn a_stored_name_is_bounded_lowercase_and_never_a_path() {
        for name in ["a", "mine", "channel_summary", "billing.due", "a-1"] {
            assert!(is_stored_name(name), "{name:?}");
        }
        assert!(is_stored_name(&"a".repeat(64)));
        for refused in ["", "Mine", "1st", "_mine", "a/b", "a b", "é"] {
            assert!(!is_stored_name(refused), "{refused:?}");
        }
        assert!(!is_stored_name(&"a".repeat(65)));
    }
}
