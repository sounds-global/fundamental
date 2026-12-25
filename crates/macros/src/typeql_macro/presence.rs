//! [`Presence`]: `{Type::alive($v)}` and `{Type::deleted($v)}`, what a model's soft delete
//! asks of a variable.

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::{quote, quote_spanned};
use syn::{Error, Ident, Path, Result};

use super::lower::Hole;
use super::paths::typeql_path;
use crate::derives::core_path;

/// How the form is written, said where it is written otherwise.
const WRITTEN: &str = "what a soft delete asks of a variable is written `{Type::alive($v)}` or \
                       `{Type::deleted($v)}`: a model, and one variable";

/// A hole that asks whether the instance a variable stands for is soft-deleted.
pub(crate) struct Presence {
    /// The expression of the `QueryPart` the statements are written from when the query is
    /// made: the markers are consts of the model, known once its type is.
    pub(crate) part: TokenStream,
    /// The variable asked about, without its `$`.
    variable: String,
    /// Whether the deleted are kept, and not the rest.
    deleted: bool,
}

impl Presence {
    /// The form written in `hole`, or `None` when the hole is another: a label or a value.
    /// A hole that ends in `($…)` is this form, since no Rust expression holds a `$`.
    pub(crate) fn of(hole: &Hole) -> Option<Result<Self>> {
        let mut trees: Vec<TokenTree> = hole.tokens.clone().into_iter().collect();
        let asked = match trees.pop() {
            Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis => {
                group.stream()
            }
            _ => return None,
        };
        let asked: Vec<TokenTree> = asked.into_iter().collect();
        if !matches!(asked.first(), Some(TokenTree::Punct(punct)) if punct.as_char() == '$') {
            return None;
        }
        Some(Self::parsed(hole, &asked, trees.into_iter().collect()))
    }

    fn parsed(hole: &Hole, asked: &[TokenTree], named: TokenStream) -> Result<Self> {
        let refused = || Error::new(hole.span, WRITTEN);
        let variable = match asked {
            [_, TokenTree::Ident(name)] if name != "_" => name.to_string(),
            _ => return Err(refused()),
        };
        let mut path: Path = syn::parse2(named).map_err(|_| refused())?;
        let asks = path.segments.pop().ok_or_else(refused)?.into_value();
        let deleted = match asks.ident.to_string().as_str() {
            "alive" => false,
            "deleted" => true,
            _ => return Err(refused()),
        };
        if path.segments.is_empty() || !asks.arguments.is_none() {
            return Err(refused());
        }
        path.segments.pop_punct();
        Ok(Self {
            part: part(hole, &path, &asks.ident, &variable, deleted),
            variable,
            deleted,
        })
    }

    /// What stands for the statements in the text the grammar checks: those of a model with a
    /// marker, named by the placeholder `marker`, without the last `;` as the part is written.
    pub(crate) fn check(&self, marker: &str) -> String {
        let variable = &self.variable;
        if self.deleted {
            format!("${variable} has {marker} $_")
        } else {
            format!("not {{ ${variable} has {marker} $_; }}")
        }
    }

    /// The variable the statements name a deleted player by, without its `$`: one the query
    /// may not name itself. `None` for the deleted, whose statement names no other.
    pub(crate) fn reserved(&self) -> Option<String> {
        (!self.deleted).then(|| format!("d_{}", self.variable))
    }

    /// Why the query may not name the variable `reserved`.
    pub(crate) fn refusal(&self, reserved: &str) -> String {
        format!(
            "`${reserved}` is the name `alive(${})` gives a deleted player of a relation: use \
             another",
            self.variable
        )
    }
}

/// The `QueryPart` of the form, with the check that the model at `path` has what it asks for.
fn part(hole: &Hole, path: &Path, asks: &Ident, variable: &str, deleted: bool) -> TokenStream {
    let typeql = typeql_path();
    let core = core_path();
    let model = quote!(<#path as #core::model::typeql::query::Queryable>);
    let named = quote!(#path).to_string().replace(' ', "");
    let (variant, holds, message) = if deleted {
        (
            quote!(Deleted),
            quote!(marker().is_some()),
            format!(
                "`{named}` is not soft-deletable: `{{{named}::{asks}(${variable})}}` could match \
                 nothing. Declare the model `soft_delete`, or drop the statement"
            ),
        )
    } else {
        (
            quote!(Alive),
            quote!(hides()),
            format!(
                "`{named}` is not soft-deletable, and no player of it is: \
                 `{{{named}::{asks}(${variable})}}` would leave nothing out. Declare the model \
                 `soft_delete`, or drop the statement"
            ),
        )
    };
    // The message is the format string of `assert!`: its braces are written doubled.
    let message = message.replace('{', "{{").replace('}', "}}");
    // A const item, which is evaluated wherever the crate is checked; an inline `const {}` is
    // not until code is generated. Under the hole's span: a model with nothing to ask for is
    // reported where it is named.
    quote_spanned! {hole.span=>
        #typeql::QueryPart::#variant {
            variable: #variable,
            model: #model::LABEL,
            soft_delete: {
                const _: () = ::core::assert!(#model::SOFT_DELETE.#holds, #message);
                #model::SOFT_DELETE
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr as _;

    use proc_macro2::Span;

    use super::super::lower::Position;
    use super::*;

    fn of(source: &str) -> Option<Result<Presence>> {
        Presence::of(&Hole {
            position: Position::Value,
            tokens: TokenStream::from_str(source).expect("tokens"),
            span: Span::call_site(),
        })
    }

    fn written(source: &str) -> Presence {
        of(source).expect("the form").expect("well written")
    }

    fn refused(source: &str) -> String {
        match of(source).expect("the form") {
            Ok(_) => panic!("`{source}` is taken"),
            Err(refusal) => refusal.to_string(),
        }
    }

    #[test]
    fn alive_denies_the_marker_and_reserves_the_name_of_a_deleted_player() {
        let alive = written("models::Author::alive($a)");
        assert_eq!(
            alive.check("fundamental_label_0"),
            "not { $a has fundamental_label_0 $_; }"
        );
        assert_eq!(alive.reserved().as_deref(), Some("d_a"));
        let part = alive.part.to_string();
        assert!(part.contains("QueryPart :: Alive"), "{part}");
        assert!(part.contains("variable : \"a\""), "{part}");
        assert!(part.contains("SOFT_DELETE . hides ()"), "{part}");
        assert!(
            part.contains("`models::Author` is not soft-deletable, and no player"),
            "{part}"
        );
    }

    #[test]
    fn deleted_asks_for_the_marker_and_names_no_other_variable() {
        let deleted = written("Author::deleted($gone)");
        assert_eq!(
            deleted.check("fundamental_label_3"),
            "$gone has fundamental_label_3 $_"
        );
        assert_eq!(deleted.reserved(), None);
        let part = deleted.part.to_string();
        assert!(part.contains("QueryPart :: Deleted"), "{part}");
        assert!(part.contains("marker () . is_some ()"), "{part}");
        assert!(
            part.contains("`{{Author::deleted($gone)}}` could match nothing"),
            "{part}"
        );
    }

    #[test]
    fn a_hole_that_asks_no_variable_in_parentheses_is_another_form() {
        for other in [
            "Author",
            "Author::name",
            "name",
            "Author::alive(a)",
            "names[0]",
        ] {
            assert!(of(other).is_none(), "{other}");
        }
    }

    #[test]
    fn a_form_that_is_not_a_model_and_one_variable_is_refused_with_how_it_is_written() {
        for wrong in [
            "Author::living($a)",
            "alive($a)",
            "Author::alive($a, $b)",
            "Author::alive($)",
            "Author::alive($_)",
            "Author::alive::<u8>($a)",
            "Author.alive($a)",
        ] {
            assert!(refused(wrong).contains("{Type::alive($v)}"), "{wrong}");
        }
    }
}
