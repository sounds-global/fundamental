//! [`Body`]: a query's text as the code that makes it, and as the text the grammar checks.

use proc_macro2::{Span, TokenStream, TokenTree};
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::{Error, Expr, Ident, LitStr, Result, Token};

use super::hole::{Filled, bound as bind, fill};
use super::lower::{Hole, Piece, Position, lower};
use super::paths::typeql_path;
use super::presence::Presence;

/// A query, lowered.
pub(crate) struct Body {
    /// The `QueryPart`s of the text, in order.
    pub(crate) parts: Vec<TokenStream>,
    /// The text with a placeholder for every label: what TypeDB's grammar is asked about.
    pub(crate) check: String,
    /// The values bound, each under its variable's name.
    pub(crate) bound: Vec<(String, TokenStream)>,
    /// The variables its `{Type::alive($v)}` name themselves, each with why the query, or a
    /// function it is the body of, may not.
    pub(crate) reserved: Vec<(String, String)>,
}

/// The string form: `"…", name = value, …`.
struct Written {
    text: LitStr,
    bound: Vec<(Ident, Expr)>,
}

impl Parse for Written {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let text = input.parse()?;
        let mut bound = Vec::new();
        while input.parse::<Option<Token![,]>>()?.is_some() && !input.is_empty() {
            let name = input.parse()?;
            input.parse::<Token![=]>()?;
            bound.push((name, input.parse()?));
        }
        Ok(Self { text, bound })
    }
}

impl Body {
    /// The body written as `tokens`: TypeQL in tokens, or one string and the values it binds.
    /// `values` says whether a value may be bound in it.
    pub(crate) fn of(tokens: TokenStream, values: bool) -> Result<Self> {
        let string = matches!(
            tokens.clone().into_iter().next(),
            Some(TokenTree::Literal(first)) if first.to_string().starts_with(['"', 'r'])
        );
        let body = if string {
            Self::written(syn::parse2(tokens)?)?
        } else {
            Self::lowered(tokens)?
        };
        match body.bound.first() {
            Some((_, value)) if !values => Err(Error::new_spanned(
                value,
                "a function takes its values as arguments: name the argument's variable, as \
                 `$name`, where the body uses it",
            )),
            _ => Ok(body),
        }
    }

    fn lowered(tokens: TokenStream) -> Result<Self> {
        let typeql = typeql_path();
        let (pieces, variables) = lower(tokens)?;
        if let Some(taken) = variables.iter().find(|name| is_generated(name)) {
            return Err(Error::new(
                Span::call_site(),
                format!("`${taken}` is a name `typeql!` binds values under: use another"),
            ));
        }
        let mut body = Self {
            parts: Vec::new(),
            check: String::new(),
            bound: Vec::new(),
            reserved: Vec::new(),
        };
        let mut text = String::new();
        let mut labels = 0_usize;
        for piece in pieces {
            match piece {
                Piece::Text(written) => text.push_str(&written),
                Piece::Hole(hole) => body.hole(&hole, &mut text, &mut labels)?,
            }
        }
        body.text(&typeql, &mut text);
        match body
            .reserved
            .iter()
            .find(|(name, _)| variables.contains(name))
        {
            Some((_, refusal)) => Err(Error::new(Span::call_site(), refusal)),
            None => Ok(body),
        }
    }

    /// Writes `hole` after `text`: a part of its own, with a placeholder numbered from
    /// `labels` in the checked text, unless it is a value, which is a variable of the text.
    fn hole(&mut self, hole: &Hole, text: &mut String, labels: &mut usize) -> Result<()> {
        let typeql = typeql_path();
        let placeholder = format!("fundamental_label_{labels}");
        let (part, check) = if let Some(presence) = Presence::of(hole) {
            let presence = presence?;
            if let Some(reserved) = presence.reserved() {
                let refusal = presence.refusal(&reserved);
                self.reserved.push((reserved, refusal));
            }
            let check = presence.check(&placeholder);
            (presence.part, check)
        } else {
            match fill(hole)? {
                Filled::Value(value) => {
                    text.push_str(&self.bind(value, hole.position == Position::Owned));
                    return Ok(());
                }
                Filled::Label(label) => (quote!(#typeql::QueryPart::Label(#label)), placeholder),
            }
        };
        self.text(&typeql, text);
        self.check.push_str(&check);
        self.parts.push(part);
        *labels += 1;
        Ok(())
    }

    /// Binds `value` under the next name, and answers what stands for it in the text: the
    /// variable, compared for equality where it is the value an owned attribute holds.
    fn bind(&mut self, value: TokenStream, owned: bool) -> String {
        let name = format!("bound_{}", self.bound.len());
        let compared = if owned { "== " } else { "" };
        let written = format!("{compared}${name}");
        self.bound.push((name, value));
        written
    }

    /// Moves `text` into the body as its next part.
    fn text(&mut self, typeql: &TokenStream, text: &mut String) {
        if text.is_empty() {
            return;
        }
        self.check.push_str(text);
        let written = std::mem::take(text);
        self.parts.push(quote!(#typeql::QueryPart::Text(#written)));
    }

    fn written(written: Written) -> Result<Self> {
        let typeql = typeql_path();
        let text = written.text.value();
        let mut bound = Vec::new();
        for (name, value) in written.bound {
            let variable = name.to_string();
            if variable.starts_with('_') || !mentions(&text, &variable) {
                return Err(Error::new(
                    name.span(),
                    format!(
                        "`{variable}` is bound and the query has no `${variable}`: a value is \
                         bound to a variable the query names"
                    ),
                ));
            }
            bound.push((variable, bind(&value)));
        }
        Ok(Self {
            parts: vec![quote!(#typeql::QueryPart::Text(#text))],
            check: text,
            bound,
            reserved: Vec::new(),
        })
    }
}

/// Whether `name` is one a value is bound under: `bound_` and a number.
fn is_generated(name: &str) -> bool {
    name.strip_prefix("bound_")
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether `text` names the variable `$name`, and not only a longer one that starts with it.
fn mentions(text: &str, name: &str) -> bool {
    let variable = format!("${name}");
    text.match_indices(&variable).any(|(at, _)| {
        !text[at + variable.len()..]
            .starts_with(|next: char| next.is_alphanumeric() || next == '_' || next == '-')
    })
}

#[cfg(test)]
mod tests {
    use std::str::FromStr as _;

    use super::*;

    fn body(source: &str) -> Result<Body> {
        Body::of(TokenStream::from_str(source).expect("tokens"), true)
    }

    #[test]
    fn labels_are_placeholders_and_values_are_variables_in_the_checked_text() {
        let body = body("match $p isa {Person}, has {Person::name} $n; $n == {name}; select $p;")
            .expect("a body");
        assert_eq!(
            body.check,
            "match $p isa fundamental_label_0, has fundamental_label_1 $n; $n == $bound_0; \
             select $p;"
        );
        assert_eq!(body.parts.len(), 5);
        assert_eq!(body.bound.len(), 1);
        assert_eq!(body.bound[0].0, "bound_0");
    }

    #[test]
    fn a_value_an_attribute_holds_is_compared_with_it() {
        let body = body("insert $p has {Person::age} {age}, has nick {nick};").expect("a body");
        assert_eq!(
            body.check,
            "insert $p has fundamental_label_0 == $bound_0, has nick == $bound_1;"
        );
    }

    #[test]
    fn the_string_form_binds_the_variables_it_is_given() {
        let body =
            body(r#""match $p has name $n; $n like '^A'; $n == $n;", n = wanted"#).expect("a body");
        assert_eq!(body.check, "match $p has name $n; $n like '^A'; $n == $n;");
        assert_eq!(body.bound[0].0, "n");
    }

    #[test]
    fn a_value_bound_to_no_variable_of_the_string_is_refused() {
        let refused = body(r#""match $p has name $name;", n = wanted"#)
            .err()
            .expect("refused");
        assert!(refused.to_string().contains("has no `$n`"), "{refused}");
    }

    #[test]
    fn a_variable_named_as_a_bound_value_is_refused() {
        let refused = body("match $bound_0 isa person;").err().expect("refused");
        assert!(refused.to_string().contains("$bound_0"), "{refused}");
    }

    #[test]
    fn what_a_soft_delete_asks_is_a_part_checked_as_the_statements_of_a_marker() {
        let body = body(
            "match $a isa {Author}; {Author::alive($a)}; \
             not { $b isa {Author}; {Author::deleted($b)}; }; select $a;",
        )
        .expect("a body");
        assert_eq!(
            body.check,
            "match $a isa fundamental_label_0; not { $a has fundamental_label_1 $_; }; \
             not { $b isa fundamental_label_2; $b has fundamental_label_3 $_; }; select $a;"
        );
        assert_eq!(body.parts.len(), 9);
        let parts: Vec<String> = body.parts.iter().map(ToString::to_string).collect();
        assert!(parts[3].contains("QueryPart :: Alive"), "{}", parts[3]);
        assert!(parts[7].contains("QueryPart :: Deleted"), "{}", parts[7]);
        assert!(body.bound.is_empty());
        assert_eq!(body.reserved.len(), 1);
        assert_eq!(body.reserved[0].0, "d_a");
    }

    #[test]
    fn the_variable_alive_names_a_deleted_player_by_is_refused() {
        let refused = body("match $w links ($d_w); {Authorship::alive($w)};")
            .err()
            .expect("refused");
        assert!(
            refused
                .to_string()
                .contains("`$d_w` is the name `alive($w)` gives"),
            "{refused}"
        );
        body("match $w links ($d_w); {Authorship::deleted($w)};").expect("no name is taken");
        body("match $w links ($d_x); {Authorship::alive($w)};").expect("another name");
    }

    #[test]
    fn what_a_soft_delete_asks_is_refused_where_no_statement_stands() {
        let body = body("match $a isa {Author::alive($a)};").expect("a body");
        assert_eq!(
            body.check,
            "match $a isa not { $a has fundamental_label_0 $_; };"
        );
        typeql::parse_query(&body.check).expect_err("the grammar refuses it");
    }

    #[test]
    fn a_function_body_binds_no_value() {
        let tokens = TokenStream::from_str("match $p has name {name}; return { $p };");
        let refused = Body::of(tokens.expect("tokens"), false)
            .err()
            .expect("refused");
        assert!(refused.to_string().contains("as arguments"), "{refused}");
    }
}
