//! One entry of `#[entity(plays(...))]` as it is written, and the name of the handle method
//! that leads from the entity to the relation.

use syn::ext::IdentExt as _;
use syn::parse::{Parse, ParseStream};
use syn::{Ident, Path, Token};

use super::plays_role::PlaysRole;
use crate::derives::case::to_snake_case;

/// `Relation::role`, or `Relation::role as name`.
pub(super) struct Declared {
    path: Path,
    alias: Option<Ident>,
}

impl Parse for Declared {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let path: Path = input.parse()?;
        let alias = if input.peek(Token![as]) {
            input.parse::<Token![as]>()?;
            Some(input.parse()?)
        } else {
            None
        };
        Ok(Self { path, alias })
    }
}

impl Declared {
    /// The role this entry declares, under the name it gives the traversal, if any.
    pub(super) fn into_role(self) -> syn::Result<PlaysRole> {
        let mut role = PlaysRole::of(self.path)?;
        role.alias = self.alias;
        Ok(role)
    }
}

/// The name of the handle method that leads to the relation of `role`: the one given with
/// `as`, or the relation's and the role's names in snake case, as `employment_employee`.
pub(super) fn method_name(role: &PlaysRole) -> Ident {
    if let Some(alias) = &role.alias {
        return alias.clone();
    }
    let relation = role
        .relation
        .segments
        .last()
        .map(|segment| to_snake_case(&segment.ident.unraw().to_string()))
        .unwrap_or_default();
    Ident::new(
        &format!("{relation}_{}", role.role.unraw()),
        role.role.span(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use syn::parse_quote;

    fn role(declared: Declared) -> PlaysRole {
        declared.into_role().expect("a role")
    }

    #[test]
    fn a_traversal_is_named_by_its_relation_and_its_role() {
        let employee = role(parse_quote!(Employment::employee));
        assert_eq!(method_name(&employee), "employment_employee");
        let reader = role(parse_quote!(crate::library::BookLoan::reader));
        assert_eq!(method_name(&reader), "book_loan_reader");
    }

    #[test]
    fn a_name_given_with_as_is_the_traversals_name() {
        let employee = role(parse_quote!(Employment::employee as employments));
        assert_eq!(method_name(&employee), "employments");
        assert_eq!(employee.written(), "Employment::employee");
    }

    #[test]
    fn an_as_with_no_name_is_refused() {
        let refused: syn::Result<Declared> = syn::parse_str("Employment::employee as");
        assert!(refused.is_err());
    }
}
