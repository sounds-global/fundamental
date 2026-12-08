//! The name a `#[slice]`, `#[projection]` or `#[job]` is stored under: the function's, unless one
//! is given.

use syn::ext::IdentExt;
use syn::parse::ParseStream;
use syn::{Ident, LitStr, Token};

use super::named_declaration::NamedDeclaration;

/// The longest stored name, as `fundamental_db::ident::is_stored_name` bounds it.
const MAX_LEN: usize = 64;

/// The name a declaration's attribute gives it, when it gives one.
pub(crate) struct StoredName(pub(crate) Option<LitStr>);

impl StoredName {
    /// Parses the optional last argument, `"name"` or `name = "name"`, with the comma before it.
    pub(crate) fn parse_trailing(input: ParseStream) -> syn::Result<Self> {
        if input.is_empty() {
            return Ok(Self(None));
        }
        input.parse::<Token![,]>()?;
        if input.is_empty() {
            return Ok(Self(None));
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
        Ok(Self(Some(name)))
    }

    /// The given name, or `function`'s own; refused unless it is a stored name.
    pub(crate) fn resolve(
        &self,
        function: &Ident,
        declaration: NamedDeclaration,
    ) -> syn::Result<LitStr> {
        match &self.0 {
            Some(name) if is_stored_name(&name.value()) => Ok(name.clone()),
            Some(name) => Err(syn::Error::new_spanned(
                name,
                format!(
                    "`{}` is not a valid {declaration} name: {}",
                    name.value(),
                    rule()
                ),
            )),
            None => {
                let inferred = function.unraw().to_string();
                if is_stored_name(&inferred) {
                    Ok(LitStr::new(&inferred, function.span()))
                } else {
                    Err(syn::Error::new_spanned(
                        function,
                        format!(
                            "the function's name `{inferred}` is not a valid {declaration} name: \
                             {}; give the {declaration} one with `name = \"…\"`",
                            rule()
                        ),
                    ))
                }
            }
        }
    }
}

/// What a stored name is, for the error that refuses one.
fn rule() -> String {
    format!(
        "a stored name starts with a lowercase letter and holds at most {MAX_LEN} of \
         `a-z`, `0-9`, `.`, `_` and `-`"
    )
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
    use fundamental::db::ident;
    use proc_macro2::{Span, TokenStream};
    use quote::quote;
    use syn::parse::Parser;

    fn trailing(tokens: TokenStream) -> syn::Result<Option<String>> {
        StoredName::parse_trailing
            .parse2(tokens)
            .map(|name| name.0.map(|name| name.value()))
    }

    fn resolved(given: Option<&str>, function: &str) -> Result<String, String> {
        StoredName(given.map(|name| LitStr::new(name, Span::call_site())))
            .resolve(
                &Ident::new(function, Span::call_site()),
                NamedDeclaration::Slice,
            )
            .map(|name| name.value())
            .map_err(|err| err.to_string())
    }

    #[test]
    fn no_last_argument_gives_no_name() {
        assert_eq!(trailing(quote!()).expect("parses"), None);
    }

    #[test]
    fn a_lone_trailing_comma_gives_no_name() {
        assert_eq!(trailing(quote!(,)).expect("parses"), None);
    }

    #[test]
    fn a_literal_is_the_name() {
        assert_eq!(
            trailing(quote!(, "mine")).expect("parses").as_deref(),
            Some("mine")
        );
    }

    #[test]
    fn a_name_key_holds_the_name() {
        assert_eq!(
            trailing(quote!(, name = "mine",))
                .expect("parses")
                .as_deref(),
            Some("mine")
        );
    }

    #[test]
    fn another_key_is_refused_with_the_two_forms() {
        let err = trailing(quote!(, was = "mine")).expect_err("only `name`");
        assert!(err.to_string().contains("`name = \"mine\"`"), "{err}");
    }

    #[test]
    fn the_functions_name_is_used_when_none_is_given() {
        assert_eq!(resolved(None, "mine"), Ok("mine".to_string()));
    }

    #[test]
    fn a_given_name_replaces_the_functions() {
        assert_eq!(resolved(Some("kept"), "mine"), Ok("kept".to_string()));
    }

    #[test]
    fn a_raw_identifier_gives_its_name_without_the_prefix() {
        let function = Ident::new_raw("type", Span::call_site());
        let name = StoredName(None)
            .resolve(&function, NamedDeclaration::Slice)
            .expect("a stored name");
        assert_eq!(name.value(), "type");
    }

    #[test]
    fn a_given_name_that_is_not_a_stored_name_is_refused_with_the_rule() {
        let err = resolved(Some("Mine"), "mine").expect_err("an uppercase letter");
        assert_eq!(
            err,
            "`Mine` is not a valid slice name: a stored name starts with a lowercase letter \
             and holds at most 64 of `a-z`, `0-9`, `.`, `_` and `-`"
        );
    }

    #[test]
    fn a_function_name_that_is_not_a_stored_name_is_refused_asking_for_one() {
        let err = resolved(None, "_mine").expect_err("a leading underscore");
        assert_eq!(
            err,
            "the function's name `_mine` is not a valid slice name: a stored name starts with \
             a lowercase letter and holds at most 64 of `a-z`, `0-9`, `.`, `_` and `-`; give \
             the slice one with `name = \"…\"`"
        );
    }

    #[test]
    fn a_bounded_lowercase_name_is_a_stored_name() {
        for name in ["a", "mine", "channel_summary", "billing.due", "a-1"] {
            assert!(is_stored_name(name), "{name:?}");
        }
    }

    #[test]
    fn a_name_of_the_longest_length_is_a_stored_name() {
        assert!(is_stored_name(&"a".repeat(MAX_LEN)));
    }

    #[test]
    fn a_name_past_the_longest_length_is_refused() {
        assert!(!is_stored_name(&"a".repeat(MAX_LEN + 1)));
    }

    #[test]
    fn the_rule_is_the_one_fundamental_db_holds_stored_names_to() {
        let edges = ["a".repeat(63), "a".repeat(64), "a".repeat(65)];
        let names = [
            "a",
            "mine",
            "channel_summary",
            "billing.due",
            "a-1",
            "",
            "Mine",
            "1st",
            "_mine",
            ".mine",
            "-mine",
            "a/b",
            "a b",
            "é",
        ];
        for name in names.into_iter().chain(edges.iter().map(String::as_str)) {
            assert_eq!(
                is_stored_name(name),
                ident::is_stored_name(name),
                "{name:?}"
            );
        }
    }

    #[test]
    fn an_empty_capitalised_or_path_like_name_is_refused() {
        for refused in ["", "Mine", "1st", "_mine", "a/b", "a b", "é"] {
            assert!(!is_stored_name(refused), "{refused:?}");
        }
    }
}
