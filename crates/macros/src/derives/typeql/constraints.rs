//! The value constraints an attribute or a field declares: `regex`, `values` and `range`.

use fundamental_core::model::typeql::StringLiteral;
use proc_macro2::TokenStream;
use quote::quote;
use syn::meta::ParseNestedMeta;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Lit, LitStr, Token, parenthesized};

/// The constraints read from one `#[attribute(...)]` or `#[entity(...)]`.
#[derive(Default)]
pub(super) struct Constraints {
    regex: Option<LitStr>,
    values: Vec<String>,
    range: Option<(Option<String>, Option<String>)>,
}

impl Constraints {
    /// Reads `meta` when it is `regex = "…"`, `values(…)` or `range(min = …, max = …)`, and
    /// says whether it was one of them.
    pub(super) fn take(&mut self, meta: &ParseNestedMeta<'_>) -> syn::Result<bool> {
        if meta.path.is_ident("regex") {
            self.regex = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("values") {
            let content;
            parenthesized!(content in meta.input);
            let values = Punctuated::<Literal, Token![,]>::parse_terminated(&content)?;
            if values.is_empty() {
                return Err(meta.error("`values(…)` names at least one value"));
            }
            self.values = values.into_iter().map(|literal| literal.0).collect();
        } else if meta.path.is_ident("range") {
            self.range = Some(range_of(meta)?);
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// Whether nothing is constrained.
    pub(super) const fn is_empty(&self) -> bool {
        self.regex.is_none() && self.values.is_empty() && self.range.is_none()
    }

    /// The `regex` literal, for a check that the value it constrains is a string.
    pub(super) fn regex(&self) -> Option<&LitStr> {
        self.regex.as_ref()
    }

    /// The constraints as a `&'static [ValueConstraint]` expression.
    pub(super) fn tokens(&self, core: &TokenStream) -> TokenStream {
        let constraint = quote!(#core::model::typeql::ValueConstraint);
        let regex = self
            .regex
            .iter()
            .map(|regex| quote!(#constraint::Regex(#regex)));
        let values = (!self.values.is_empty()).then(|| {
            let values = &self.values;
            quote!(#constraint::Values(&[#(#values),*]))
        });
        let range = self.range.as_ref().map(|(from, to)| {
            let from = optional(from.as_deref());
            let to = optional(to.as_deref());
            quote!(#constraint::Range { from: #from, to: #to })
        });
        let all = regex.chain(values).chain(range);
        quote!(&[#(#all),*])
    }
}

/// `range(min = …, max = …)`, with either bound left out for an open end.
fn range_of(meta: &ParseNestedMeta<'_>) -> syn::Result<(Option<String>, Option<String>)> {
    let (mut from, mut to) = (None, None);
    meta.parse_nested_meta(|bound| {
        if bound.path.is_ident("min") {
            from = Some(bound.value()?.parse::<Literal>()?.0);
            Ok(())
        } else if bound.path.is_ident("max") {
            to = Some(bound.value()?.parse::<Literal>()?.0);
            Ok(())
        } else {
            Err(bound.error("unknown bound; valid: min = …, max = …"))
        }
    })?;
    if from.is_none() && to.is_none() {
        return Err(meta.error("`range(…)` names `min`, `max` or both"));
    }
    Ok((from, to))
}

fn optional(literal: Option<&str>) -> TokenStream {
    match literal {
        Some(literal) => quote!(::core::option::Option::Some(#literal)),
        None => quote!(::core::option::Option::None),
    }
}

/// A Rust literal written as the TypeQL literal of the same value.
struct Literal(String);

impl Parse for Literal {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let sign = if input.parse::<Option<Token![-]>>()?.is_some() {
            "-"
        } else {
            ""
        };
        let literal: Lit = input.parse()?;
        let written = match &literal {
            Lit::Str(text) if sign.is_empty() => StringLiteral(&text.value()).to_string(),
            Lit::Int(number) => format!("{sign}{}", number.base10_digits()),
            Lit::Float(number) => format!("{sign}{}", number.base10_digits()),
            Lit::Bool(flag) if sign.is_empty() => flag.value.to_string(),
            _ => {
                return Err(syn::Error::new_spanned(
                    &literal,
                    "a constraint value is a string, an integer, a float or a boolean",
                ));
            }
        };
        Ok(Self(written))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use syn::parse_quote;

    /// The constraints of `#[entity(...)]`, written out as tokens.
    fn written(attribute: &syn::Attribute) -> syn::Result<String> {
        let mut constraints = Constraints::default();
        attribute.parse_nested_meta(|meta| {
            if constraints.take(&meta)? {
                Ok(())
            } else {
                Err(meta.error("unknown"))
            }
        })?;
        Ok(constraints.tokens(&quote!(core)).to_string())
    }

    #[test]
    fn a_regex_is_kept_as_its_pattern() {
        let tokens = written(&parse_quote!(#[entity(regex = "^a+$")])).expect("parsed");
        assert!(tokens.contains(r#"Regex ("^a+$")"#), "{tokens}");
    }

    #[test]
    fn values_are_written_as_typeql_literals() {
        let tokens = written(&parse_quote!(#[entity(values("draft", 3, true))])).expect("parsed");
        assert!(tokens.contains(r#""\"draft\"" , "3" , "true""#), "{tokens}");
    }

    #[test]
    fn a_range_takes_a_negative_bound_and_an_open_end() {
        let tokens = written(&parse_quote!(#[entity(range(min = -5))])).expect("parsed");
        assert!(
            tokens.contains(r#"from : :: core :: option :: Option :: Some ("-5")"#),
            "{tokens}"
        );
        assert!(
            tokens.contains("to : :: core :: option :: Option :: None"),
            "{tokens}"
        );
    }

    #[test]
    fn an_empty_values_list_or_range_is_refused() {
        assert!(written(&parse_quote!(#[entity(values())])).is_err());
        assert!(written(&parse_quote!(#[entity(range())])).is_err());
    }

    #[test]
    fn a_value_that_is_no_literal_is_refused() {
        assert!(written(&parse_quote!(#[entity(values(b'a'))])).is_err());
    }
}
