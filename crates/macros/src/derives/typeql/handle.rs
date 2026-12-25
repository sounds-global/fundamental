//! The typed query handle `#[derive(Entity)]` and `#[derive(Relation)]` generate for a model:
//! a field accessor for each attribute it owns, and a method for each role that leads on.
//!
//! The handle lives in an anonymous `const`, so it adds no name to the model's module and no
//! method to the model: it is reached only as the model's `Queryable::Fields`.
//!
//! A subtype's handle holds its supertype's under the name of the field that embeds the
//! supertype's model, and dereferences to it: what the subtype inherits is reached both as the
//! model's fields are (`post.content.title`) and as if it were the subtype's own (`post.title`).

use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::{DeriveInput, Ident};

use super::entity_field::EntityField;
use super::field_shape::FieldShape;
use super::owner::Owner;
use super::plays_role::PlaysRole;
use super::plays_traversal::method_name;
use super::role_field::RoleField;
use super::super_field::SuperField;
use crate::derives::core_path;

/// Where a model's type stands among the others: the supertype it embeds, and whether it is
/// abstract.
pub(super) struct Lineage<'f, 'a> {
    pub(super) parent: Option<&'f SuperField<'a>>,
    pub(super) is_abstract: bool,
}

/// What a handle has beside its fields: its traversals, and how the model is read.
struct Body {
    traversals: Vec<TokenStream>,
    read: TokenStream,
}

/// The handle of the entity `input` declares, with a traversal for each role it `plays`.
pub(super) fn entity(
    input: &DeriveInput,
    fields: &[EntityField<'_>],
    plays: &[PlaysRole],
    lineage: &Lineage<'_, '_>,
) -> syn::Result<TokenStream> {
    refuse_one_name_for_two(plays)?;
    let core = &core_path();
    let name = &input.ident;
    let traversals = plays
        .iter()
        .enumerate()
        .map(|(index, role)| relation_traversal(input, role, index, core))
        .collect();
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
    let body = Body { traversals, read };
    Ok(handle(input, Owner::Entity, fields, &body, lineage))
}

/// The handle of the relation `input` declares, with a traversal for each of its `roles`.
pub(super) fn relation(
    input: &DeriveInput,
    roles: &[RoleField<'_>],
    owned: &[EntityField<'_>],
    lineage: &Lineage<'_, '_>,
) -> TokenStream {
    let core = &core_path();
    let name = &input.ident;
    let traversals = roles
        .iter()
        .enumerate()
        .map(|(index, role)| player_traversal(input, role, index, core))
        .collect();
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
    let body = Body { traversals, read };
    handle(input, Owner::Relation, owned, &body, lineage)
}

/// The handle struct of `input`'s model, its `FieldHandle` impl and the model's `Queryable` impl.
fn handle(
    input: &DeriveInput,
    owner: Owner,
    owned: &[EntityField<'_>],
    body: &Body,
    lineage: &Lineage<'_, '_>,
) -> TokenStream {
    let Body { traversals, read } = body;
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

    let inherited = Inherited::of(lineage, &query);
    let (above, above_placed, deref, supertypes) = (
        &inherited.field,
        &inherited.placed,
        inherited.deref(&fields),
        &inherited.supertypes,
    );
    let is_abstract = lineage.is_abstract;

    quote! {
        const _: () = {
            #[doc = #doc]
            #[allow(dead_code, private_interfaces)]
            #vis struct #fields {
                #above
                #(#accessors,)*
                __var: #query::Var,
            }

            impl #query::FieldHandle for #fields {
                type Model = #name;

                fn at(var: #query::Var) -> Self {
                    Self { #above_placed #(#placed,)* __var: var }
                }
            }

            #deref

            #[allow(dead_code, private_interfaces)]
            impl #fields {
                #(#traversals)*
            }

            impl #query::Queryable for #name {
                type Fields = #fields;

                const LABEL: &'static str = <#name as #model>::TYPE.label;

                const IS_ABSTRACT: bool = #is_abstract;

                const SOFT_DELETE: #core::model::typeql::SoftDelete =
                    <#name as #model>::SOFT_DELETE;

                #supertypes

                #read
            }
        };
    }
}

/// What a subtype's handle has of its supertype's: the field that holds it, how it is placed,
/// and the labels of the types above.
#[derive(Default)]
struct Inherited {
    field: Option<TokenStream>,
    placed: Option<TokenStream>,
    target: Option<(TokenStream, syn::Ident)>,
    supertypes: Option<TokenStream>,
}

impl Inherited {
    fn of(lineage: &Lineage<'_, '_>, query: &TokenStream) -> Self {
        let Some(parent) = lineage.parent else {
            return Self::default();
        };
        let ident = parent.ident;
        let ty = parent.ty();
        let above = quote!(<#ty as #query::Queryable>);
        let doc = format!("What the model inherits: the fields of its `{ident}`.");
        Self {
            field: Some(quote! {
                #[doc = #doc]
                pub #ident: #above::Fields,
            }),
            placed: Some(quote! {
                #ident: <#above::Fields as #query::FieldHandle>::at(var.clone()),
            }),
            target: Some((quote!(#above::Fields), ident.clone())),
            supertypes: Some(quote! {
                const SUPERTYPES: &'static [&'static str] =
                    &#query::supertypes::<{ #above::SUPERTYPES.len() + 1 }>(
                        #above::LABEL,
                        #above::SUPERTYPES,
                    );
            }),
        }
    }

    /// The `Deref` of the handle `fields` to its supertype's, so what is inherited reads as
    /// the subtype's own.
    fn deref(&self, fields: &syn::Ident) -> Option<TokenStream> {
        let (target, ident) = self.target.as_ref()?;
        Some(quote! {
            impl ::core::ops::Deref for #fields {
                type Target = #target;

                fn deref(&self) -> &Self::Target {
                    &self.#ident
                }
            }
        })
    }
}

/// The handle type of `field`: one value, none or one, or a set.
fn kind(field: &EntityField<'_>, query: &TokenStream) -> TokenStream {
    match field.shape {
        FieldShape::Optional(_) if field.is_sealed() => quote!(#query::OptionalEncryptedField),
        _ if field.is_sealed() => quote!(#query::EncryptedField),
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
            #query::Traversal::new(self.__var.hop_to(
                #query::Hop::Relation {
                    relation: <#relation as #core::model::TypeqlRelation>::TYPE.label,
                    role: <#name as #core::model::TypeqlEntity>::TYPE.plays[#index].role,
                },
                <#relation as #core::model::TypeqlRelation>::SOFT_DELETE,
            ))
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
            #query::Traversal::new(self.__var.hop_to(
                #query::Hop::Player {
                    role: <#name as #core::model::TypeqlRelation>::TYPE.relates[#index].name,
                },
                <#player as #core::model::TypeqlEntity>::SOFT_DELETE,
            ))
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
