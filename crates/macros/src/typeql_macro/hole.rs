//! What a `{…}` of a query becomes: a label a model declares, or a bound value.

use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};
use syn::spanned::Spanned as _;
use syn::{Error, Expr, Ident, Path, Result};

use super::lower::{Hole, Position};
use super::paths::typeql_path;
use crate::derives::core_path;

/// A hole, as the expression that fills it.
pub(crate) enum Filled {
    /// An expression of a `&'static str`: a label, written into the text once checked.
    Label(TokenStream),
    /// An expression of a `Value`: bound, never written into the text.
    Value(TokenStream),
}

/// The expression that fills `hole`.
pub(crate) fn fill(hole: &Hole) -> Result<Filled> {
    let typeql = typeql_path();
    match hole.position {
        Position::Value | Position::Owned => {
            let value: Expr = syn::parse2(hole.tokens.clone()).map_err(|error| {
                Error::new(
                    error.span(),
                    format!("a bound value is a Rust expression: {error}"),
                )
            })?;
            Ok(Filled::Value(bound(&value)))
        }
        Position::Function => {
            let function = path(hole, "the name of a `#[typeql::function]`")?;
            Ok(Filled::Label(labelled(&function)))
        }
        Position::Label => {
            let named = path(
                hole,
                "a model, as `{Type}`, or its field, as `{Type::field}`",
            )?;
            Ok(Filled::Label(match field_of(&named) {
                Some((owner, field)) => {
                    let handle = handle(&owner);
                    quote!(#typeql::HandleLabel::label(&#handle.#field))
                }
                None => labelled(&named),
            }))
        }
        Position::Role => {
            let named = path(hole, "a role, as `{Relation::role}`")?;
            let Some((owner, role)) = field_of(&named) else {
                return Err(Error::new(
                    hole.span,
                    "a role is written `{Relation::role}`: the relation's model, then its role \
                     field",
                ));
            };
            let handle = handle(&owner);
            Ok(Filled::Label(
                quote!(#typeql::HandleLabel::label(#handle.#role())),
            ))
        }
    }
}

/// The expression of the `Value` that `value` is bound as. Called as a method on a reference,
/// so a value and any reference to one bind alike.
pub(crate) fn bound(value: &Expr) -> TokenStream {
    let typeql = typeql_path();
    // Under the value's own span: a type TypeDB cannot hold is reported at the value.
    quote_spanned! {value.span()=> {
        use #typeql::BindValue as _;
        #[allow(unused_parens, clippy::needless_borrow, clippy::let_and_return)]
        let bound = (&(#value)).bind_value();
        bound
    }}
}

/// The path written in `hole`, which stands where only `expected` may.
fn path(hole: &Hole, expected: &str) -> Result<Path> {
    syn::parse2(hole.tokens.clone()).map_err(|_| {
        Error::new(
            hole.span,
            format!(
                "here `{{…}}` is {expected}; a value is bound where a value may stand, as in \
                 `$n == {{name}}`"
            ),
        )
    })
}

/// The label of the type or function at `path`.
fn labelled(path: &Path) -> TokenStream {
    let typeql = typeql_path();
    quote!(<#path as #typeql::Labelled<_>>::LABEL)
}

/// The query handle of the model at `owner`.
fn handle(owner: &Path) -> TokenStream {
    let query = {
        let core = core_path();
        quote!(#core::model::typeql::query)
    };
    quote! {
        <<#owner as #query::Queryable>::Fields as #query::FieldHandle>::at(#query::Var::slot(0))
    }
}

/// `Type::field` split into the type and the field: a path of two segments or more whose
/// last starts in lower case. `None` for a path that is a type whole.
fn field_of(path: &Path) -> Option<(Path, Ident)> {
    let last = path.segments.last()?;
    let lower = last
        .ident
        .to_string()
        .starts_with(|first: char| first.is_lowercase() || first == '_');
    if path.segments.len() < 2 || !lower || !last.arguments.is_none() {
        return None;
    }
    let mut owner = path.clone();
    owner.segments = path
        .segments
        .iter()
        .take(path.segments.len() - 1)
        .cloned()
        .collect();
    Some((owner, last.ident.clone()))
}

#[cfg(test)]
mod tests {
    use syn::parse_quote;

    use super::*;

    fn split(path: Path) -> Option<(String, String)> {
        field_of(&path).map(|(owner, field)| (quote!(#owner).to_string(), field.to_string()))
    }

    #[test]
    fn a_path_ending_in_lower_case_is_a_type_and_its_field() {
        assert_eq!(
            split(parse_quote!(Person::name)),
            Some(("Person".to_owned(), "name".to_owned()))
        );
        assert_eq!(
            split(parse_quote!(crate::models::Person::full_name)),
            Some((
                "crate :: models :: Person".to_owned(),
                "full_name".to_owned()
            ))
        );
    }

    #[test]
    fn a_path_ending_in_a_type_or_of_one_segment_is_a_type_whole() {
        assert_eq!(split(parse_quote!(Person)), None);
        assert_eq!(split(parse_quote!(models::Person)), None);
        assert_eq!(split(parse_quote!(colleagues)), None);
    }
}
