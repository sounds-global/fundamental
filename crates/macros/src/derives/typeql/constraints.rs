//! The value constraints an attribute or a field declares: `regex`, `values` and `range`.

use fundamental_core::model::typeql::{RegexLiteral, StringLiteral};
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
            let regex: LitStr = meta.value()?.parse()?;
            // What the literal of a `@regex` cannot hold is refused here, not by the server.
            RegexLiteral::check(&regex.value())
                .map_err(|refusal| syn::Error::new_spanned(&regex, refusal))?;
            self.regex = Some(regex);
        } else if meta.path.is_ident("values") {
            let content;
            parenthesized!(content in meta.input);
            let values = Punctuated::<Literal, Token![,]>::parse_terminated(&content)?;
            if values.is_empty() {
                return Err(meta.error("`values(…)` names at least one value"));
            }
            self.values = values.into_iter().map(|literal| literal.0).collect();
            // Each is in TypeDB's one spelling of its value, so two alike are one value.
            let twice = (self.values.iter().enumerate())
                .find(|(at, value)| self.values.iter().skip(at + 1).any(|other| other == *value));
            if let Some((_, value)) = twice {
                return Err(meta.error(format!(
                    "`values(…)` lists {value} twice: two spellings of one value are one \
                     value to TypeDB"
                )));
            }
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
            Lit::Str(text) if sign.is_empty() => {
                let value = text.value();
                // What TypeDB would print as text it cannot read back is refused here.
                StringLiteral::check(&value)
                    .map_err(|refusal| syn::Error::new_spanned(text, refusal))?;
                StringLiteral(&value).to_string()
            }
            Lit::Int(number) => integer(sign, number)?,
            Lit::Float(number) => double(sign, number)?,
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

/// An integer as TypeDB writes it: one of 64 bits, without a leading zero.
fn integer(sign: &str, number: &syn::LitInt) -> syn::Result<String> {
    let whole: i64 = format!("{sign}{}", number.base10_digits())
        .parse()
        .map_err(|_| syn::Error::new_spanned(number, "a TypeDB integer has 64 bits"))?;
    Ok(whole.to_string())
}

/// A double as TypeDB writes it: never an exponent, and `.0` on a whole number. Rust takes
/// spellings TypeQL does not (`1.`), so the value is written and not its digits.
fn double(sign: &str, number: &syn::LitFloat) -> syn::Result<String> {
    let double = format!("{sign}{}", number.base10_digits())
        .parse::<f64>()
        .ok()
        .filter(|double| double.is_finite())
        .ok_or_else(|| syn::Error::new_spanned(number, "a TypeDB double is finite"))?;
    Ok(if double.fract() == 0.0 {
        format!("{double}.0")
    } else {
        double.to_string()
    })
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
    fn a_regex_keeps_each_backslash_and_one_that_escapes_a_quote_is_refused() {
        let tokens = written(&parse_quote!(#[entity(regex = r"^\d{3}\.$")])).expect("parsed");
        assert!(tokens.contains(r#"Regex (r"^\d{3}\.$")"#), "{tokens}");
        let refused = written(&parse_quote!(#[entity(regex = r#"^\"a\"$"#)])).expect_err("refused");
        let said = refused.to_string();
        assert!(said.contains("Write the quote bare"), "{said}");
        assert!(written(&parse_quote!(#[entity(regex = "")])).is_err());
    }

    #[test]
    fn values_are_written_as_typeql_literals() {
        let tokens = written(&parse_quote!(#[entity(values("draft", 3, true))])).expect("parsed");
        assert!(tokens.contains(r#""\"draft\"" , "3" , "true""#), "{tokens}");
    }

    #[test]
    fn a_value_keeps_a_backslash_and_one_before_a_quote_or_at_the_end_is_refused() {
        let tokens =
            written(&parse_quote!(#[entity(values(r"C:\temp", r#"a\\"b"#))])).expect("parsed");
        assert!(tokens.contains(r#""\"C:\\\\temp\"""#), "{tokens}");
        let refused = written(&parse_quote!(#[entity(values(r#"a\"b"#))])).expect_err("refused");
        assert!(
            refused.to_string().contains("before a double quote"),
            "{refused}"
        );
        let refused = written(&parse_quote!(#[entity(range(max = r"z\"))])).expect_err("refused");
        assert!(
            refused.to_string().contains("cannot end in one backslash"),
            "{refused}"
        );
    }

    #[test]
    fn a_number_is_written_as_typedb_spells_it_and_one_it_cannot_hold_is_refused() {
        let tokens =
            written(&parse_quote!(#[entity(values(007, 1e3, 0.10, 1., -2.50))])).expect("parsed");
        assert!(
            tokens.contains(r#""7" , "1000.0" , "0.1" , "1.0" , "-2.5""#),
            "{tokens}"
        );
        let refused = written(&parse_quote!(#[entity(values(9223372036854775808))]));
        assert!(
            refused
                .expect_err("refused")
                .to_string()
                .contains("64 bits")
        );
        assert!(written(&parse_quote!(#[entity(range(min = -9223372036854775808))])).is_ok());
        let refused = written(&parse_quote!(#[entity(values(1e999))]));
        assert!(refused.expect_err("refused").to_string().contains("finite"));
        let refused = written(&parse_quote!(#[entity(values(0.1, 2.0, 0.10))]));
        let said = refused.expect_err("refused").to_string();
        assert!(said.contains("lists 0.1 twice"), "{said}");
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
