//! The typed query handle `#[derive(Entity)]` and `#[derive(Relation)]` generate for a model:
//! a field accessor for each attribute it owns, and a method for each role that leads on.
//!
//! The handle lives in an anonymous `const`, so it adds no name to the model's module and no
//! method to the model: it is reached only as the model's `Queryable::Fields`.

use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::{DeriveInput, Ident};

use super::entity_field::EntityField;
use super::field_shape::FieldShape;
use super::owner::Owner;
use super::plays_role::PlaysRole;
use super::plays_traversal::method_name;
use super::role_field::RoleField;
use crate::derives::core_path;

/// The handle of the entity `input` declares, with a traversal for each role it `plays`.
pub(super) fn entity(
    input: &DeriveInput,
    fields: &[EntityField<'_>],
    plays: &[PlaysRole],
    core: &TokenStream,
) -> syn::Result<TokenStream> {
    refuse_one_name_for_two(plays)?;
    let name = &input.ident;
    let traversals = plays
        .iter()
        .enumerate()
        .map(|(index, role)| relation_traversal(input, role, index, core));
    let model = quote!(#core::model::TypeqlEntity);
    let read = quote! {
        const PLAYERS: &'static [#core::model::typeql::RolePlayer] = &[];

        fn from_parts(
            _players: #core::model::typeql::RolePlayers,
            mut owned: #core::model::typeql::OwnedValues,
        ) -> ::core::result::Result<Self, #core::model::typeql::DecodeRefusal> {
            <#name as #model>::from_owned(&mut owned)
        }
    };
    Ok(handle(input, Owner::Entity, fields, traversals, &read))
}

/// The handle of the relation `input` declares, with a traversal for each of its `roles`.
pub(super) fn relation(
    input: &DeriveInput,
    roles: &[RoleField<'_>],
    owned: &[EntityField<'_>],
    core: &TokenStream,
) -> TokenStream {
    let name = &input.ident;
    let traversals = roles
        .iter()
        .enumerate()
        .map(|(index, role)| player_traversal(input, role, index, core));
    let model = quote!(#core::model::TypeqlRelation);
    let read = quote! {
        const PLAYERS: &'static [#core::model::typeql::RolePlayer] = <#name as #model>::PLAYERS;

        fn from_parts(
            mut players: #core::model::typeql::RolePlayers,
            mut owned: #core::model::typeql::OwnedValues,
        ) -> ::core::result::Result<Self, #core::model::typeql::DecodeRefusal> {
            <#name as #model>::from_parts(&mut players, &mut owned)
        }
    };
    handle(input, Owner::Relation, owned, traversals, &read)
}

/// The handle struct of `input`'s model, its `FieldHandle` impl and the model's `Queryable` impl.
fn handle(
    input: &DeriveInput,
    owner: Owner,
    owned: &[EntityField<'_>],
    traversals: impl Iterator<Item = TokenStream>,
    read: &TokenStream,
) -> TokenStream {
    let core = &core_path();
    let name = &input.ident;
    let vis = &input.vis;
    let query = quote!(#core::model::typeql::query);
    let model = owner.model_trait(core);
    let fields = format_ident!("{name}Fields");
    let doc = format!("The typed fields of `{name}`, as a query's closures see them.");
    let accessors = owned.iter().map(|field| accessor(field, &query));
    let placed = owned.iter().enumerate().map(|(index, field)| {
        let ident = field.ident;
        let kind = kind(field, &query);
        quote!(#ident: #kind::new(var.clone(), <#name as #model>::TYPE.owns[#index].attribute))
    });

    quote! {
        const _: () = {
            #[doc = #doc]
            #[allow(dead_code, private_interfaces)]
            #vis struct #fields {
                #(#accessors,)*
                __var: #query::Var,
            }

            impl #query::FieldHandle for #fields {
                type Model = #name;

                fn at(var: #query::Var) -> Self {
                    Self { #(#placed,)* __var: var }
                }
            }

            #[allow(dead_code, private_interfaces)]
            impl #fields {
                #(#traversals)*
            }

            impl #query::Queryable for #name {
                type Fields = #fields;

                const LABEL: &'static str = <#name as #model>::TYPE.label;

                #read
            }
        };
    }
}

/// The handle type of `field`: one value, none or one, or a set.
fn kind(field: &EntityField<'_>, query: &TokenStream) -> TokenStream {
    match field.shape {
        FieldShape::One(_) => quote!(#query::Field),
        FieldShape::Optional(_) => quote!(#query::OptionalField),
        FieldShape::Set(_) => quote!(#query::SetField),
    }
}

/// The handle's field for `field`, as visible as the model's.
fn accessor(field: &EntityField<'_>, query: &TokenStream) -> TokenStream {
    let ident = field.ident;
    let vis = &field.field.vis;
    let kind = kind(field, query);
    let value = field.shape.value();
    let doc = format!("The model's `{ident}`.");
    quote! {
        #[doc = #doc]
        #vis #ident: #kind<#value>
    }
}

/// The handle method that leads from the entity to the relations it plays `role` in, the
/// `index`th it declares.
fn relation_traversal(
    input: &DeriveInput,
    role: &PlaysRole,
    index: usize,
    core: &TokenStream,
) -> TokenStream {
    let name = &input.ident;
    let vis = &input.vis;
    let query = quote!(#core::model::typeql::query);
    let method = method_name(role);
    let relation = &role.relation;
    let doc = format!("The `{}` relations this `{name}` plays in.", role.written());
    quote_spanned! {role.role.span()=>
        #[doc = #doc]
        #vis fn #method(&self) -> #query::Traversal<'_, <#relation as #query::Queryable>::Fields> {
            #query::Traversal::new(self.__var.hop(#query::Hop::Relation {
                relation: <#relation as #core::model::TypeqlRelation>::TYPE.label,
                role: <#name as #core::model::TypeqlEntity>::TYPE.plays[#index].role,
            }))
        }
    }
}

/// The handle method that leads from the relation to the players of `role`, the `index`th it
/// relates. It is named as the role's field is.
fn player_traversal(
    input: &DeriveInput,
    role: &RoleField<'_>,
    index: usize,
    core: &TokenStream,
) -> TokenStream {
    let name = &input.ident;
    let vis = &input.vis;
    let query = quote!(#core::model::typeql::query);
    let method = role.ident;
    let player = &role.player;
    let doc = format!("The players of this `{name}`'s `{method}`.");
    quote_spanned! {role.ident.span()=>
        #[doc = #doc]
        #vis fn #method(&self) -> #query::Traversal<'_, <#player as #query::Queryable>::Fields> {
            #query::Traversal::new(self.__var.hop(#query::Hop::Player {
                role: <#name as #core::model::TypeqlRelation>::TYPE.relates[#index].name,
            }))
        }
    }
}

/// Refuses two roles whose traversals would share one method name.
fn refuse_one_name_for_two(plays: &[PlaysRole]) -> syn::Result<()> {
    let names: Vec<Ident> = plays.iter().map(method_name).collect();
    for (index, name) in names.iter().enumerate() {
        if names[..index].contains(name) {
            return Err(syn::Error::new(
                name.span(),
                format!(
                    "two roles would both be traversed as `{name}`: name one of them with \
                     `as`, as `plays({} as other_name)`",
                    plays[index].written()
                ),
            ));
        }
    }
    Ok(())
}
