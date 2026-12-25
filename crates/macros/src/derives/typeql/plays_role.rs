//! One role an entity declares it plays: `Relation::role` in `#[entity(plays(...))]`.

use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};
use syn::ext::IdentExt as _;
use syn::meta::ParseNestedMeta;
use syn::punctuated::Punctuated;
use syn::{Ident, Path, PathArguments, Token, parenthesized};

use super::plays_traversal::Declared;

/// A role of a relation model, named by the relation's type and the field that declares it.
pub(super) struct PlaysRole {
    pub(super) relation: Path,
    pub(super) role: Ident,
    /// The name given with `as` to the handle's method that leads to the relation.
    pub(super) alias: Option<Ident>,
}

impl PlaysRole {
    /// Reads every `Relation::role` of one `plays(...)`.
    pub(super) fn parse_all(meta: &ParseNestedMeta<'_>) -> syn::Result<Vec<Self>> {
        let content;
        parenthesized!(content in meta.input);
        let declared = Punctuated::<Declared, Token![,]>::parse_terminated(&content)?;
        if declared.is_empty() {
            return Err(meta.error("`plays(…)` names at least one role, as `Relation::role`"));
        }
        declared.into_iter().map(Declared::into_role).collect()
    }

    /// Splits `Relation::role` into the relation's type and the role's field.
    pub(super) fn of(path: Path) -> syn::Result<Self> {
        Self::named(&path).ok_or_else(|| {
            syn::Error::new_spanned(
                &path,
                "`plays` names a role as `Relation::role`: the relation's type, then the field \
                 of it marked `#[relation(role(...))]`",
            )
        })
    }

    /// The role `path` names as `Relation::role`, or `None` when it is not of that form.
    pub(super) fn named(path: &Path) -> Option<Self> {
        if path.segments.len() < 2 {
            return None;
        }
        let mut relation = path.clone();
        let last = relation.segments.pop()?.into_value();
        relation.segments.pop_punct();
        if !matches!(last.arguments, PathArguments::None) {
            return None;
        }
        Some(Self {
            relation,
            role: last.ident,
            alias: None,
        })
    }

    /// The relation's type.
    pub(super) const fn relation(&self) -> &Path {
        &self.relation
    }

    /// The field of the relation that declares the role.
    pub(super) const fn field(&self) -> &Ident {
        &self.role
    }

    /// The role as the developer wrote it: `Employment::employee`.
    pub(super) fn written(&self) -> String {
        let relation = &self.relation;
        let relation = quote!(#relation).to_string().replace(' ', "");
        format!("{relation}::{}", self.role)
    }

    /// Refuses this role when `earlier` already declares it.
    pub(super) fn refuse_among(&self, earlier: &[Self]) -> syn::Result<()> {
        let written = self.written();
        if earlier.iter().any(|role| role.written() == written) {
            return Err(syn::Error::new(
                self.role.span(),
                format!("`{written}` is declared twice: a role is played once, remove one"),
            ));
        }
        Ok(())
    }

    /// The `Plays` of this role, which does not compile when the relation has no such role.
    pub(super) fn plays(&self, core: &TokenStream, entity: &Ident) -> TokenStream {
        let relation = &self.relation;
        let written = self.written();
        let field = self.role.unraw().to_string();
        let model = quote!(<#relation as #core::model::TypeqlRelation>);
        let message = format!(
            "`{written}` is no role: `#[entity(plays({written}))]` on `{entity}` names a field \
             of the relation marked `#[relation(role({entity}))]`, and it has no such field `{}`",
            self.role
        );
        quote_spanned! {self.role.span()=>
            match #core::model::typeql::Plays::of_field(&#model::TYPE, #model::ROLE_FIELDS, #field) {
                ::core::option::Option::Some(plays) => plays,
                ::core::option::Option::None => ::core::panic!(#message),
            }
        }
    }

    /// The compile-time check that the role, the entity's `index`th, names `entity` or one of
    /// its subtypes as its player.
    pub(super) fn check(&self, core: &TokenStream, entity: &Ident, index: usize) -> TokenStream {
        let relation = &self.relation;
        let written = self.written();
        let entity_type = quote!(<#entity as #core::model::TypeqlEntity>::TYPE);
        let message = format!(
            "`{written}` is not played by `{entity}`: the role's field names another entity, \
             which is no subtype of `{entity}`. Mark it `#[relation(role({entity}))]`, or \
             remove `{written}` from `#[entity(plays(...))]` on `{entity}`"
        );
        quote_spanned! {self.role.span()=>
            ::core::assert!(
                #core::model::typeql::RolePlayer::is_played_under(
                    <#relation as #core::model::TypeqlRelation>::PLAYERS,
                    <#relation as #core::model::TypeqlRelation>::PLAYER_ANCESTORS,
                    #entity_type.plays[#index].role,
                    #entity_type.label,
                ),
                #message
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use syn::parse_quote;

    fn roles(attribute: &syn::Attribute) -> syn::Result<Vec<String>> {
        let mut roles = Vec::new();
        attribute.parse_nested_meta(|meta| {
            roles.extend(PlaysRole::parse_all(&meta)?);
            Ok(())
        })?;
        Ok(roles.iter().map(PlaysRole::written).collect())
    }

    #[test]
    fn a_role_is_the_relations_type_then_its_field() {
        let written = roles(&parse_quote!(#[entity(plays(Employment::employee))])).expect("read");
        assert_eq!(written, ["Employment::employee"]);
    }

    #[test]
    fn one_plays_names_several_roles() {
        let written = roles(&parse_quote!(
            #[entity(plays(Employment::witnesses, crate::family::Marriage::spouse,))]
        ))
        .expect("read");
        assert_eq!(
            written,
            ["Employment::witnesses", "crate::family::Marriage::spouse"]
        );
    }

    #[test]
    fn a_role_with_no_relation_is_refused_with_the_form_to_write() {
        let refused = roles(&parse_quote!(#[entity(plays(employee))]))
            .expect_err("refused")
            .to_string();
        assert!(refused.contains("`Relation::role`"), "{refused}");
    }

    #[test]
    fn a_role_declared_twice_is_refused() {
        let employee = || PlaysRole::of(parse_quote!(Employment::employee)).expect("read");
        let employer = PlaysRole::of(parse_quote!(Employment::employer)).expect("read");
        assert!(employer.refuse_among(&[employee()]).is_ok());
        let refused = employee()
            .refuse_among(&[employee()])
            .expect_err("refused")
            .to_string();
        assert!(refused.contains("declared twice"), "{refused}");
    }

    #[test]
    fn an_empty_plays_is_refused() {
        assert!(roles(&parse_quote!(#[entity(plays())])).is_err());
    }

    #[test]
    fn a_role_with_type_arguments_is_refused() {
        assert!(roles(&parse_quote!(#[entity(plays(Employment::employee<T>))])).is_err());
    }
}
