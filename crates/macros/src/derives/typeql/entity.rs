//! `#[derive(Entity)]`: a struct as a TypeDB entity type.

use proc_macro::TokenStream;
use quote::quote;
use syn::{DeriveInput, LitStr, parse_macro_input};

use super::entity_field::EntityField;
use super::label::{checked_label, to_kebab_case};
use super::owner::Owner;
use super::plays_role::PlaysRole;
use crate::derives::core_path;

pub(crate) fn derive(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand(&input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

fn expand(input: &DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let name = &input.ident;
    let named = Owner::Entity.named_fields(input)?;

    let EntityAttrs { name: given, plays } = parse_attrs(input)?;
    let label = match &given {
        Some(given) => given.value(),
        None => to_kebab_case(&name.to_string()),
    };
    checked_label(
        &label,
        given.as_ref().map_or_else(|| name.span(), LitStr::span),
    )?;

    let fields = named
        .named
        .iter()
        .map(|field| EntityField::parse(field, &label, Owner::Entity))
        .collect::<syn::Result<Vec<_>>>()?;
    let id = the_id(input, &fields)?;

    let core = core_path();
    let type_name = name.to_string();
    let id_type = &id.field.ty;
    let played = plays.iter().map(|role| role.plays(&core, name));
    let entity = entity_impl(name, &label, &fields, id, &quote!(&[#(#played),*]));
    let checks = fields.iter().map(|field| field.checks(&core, name));
    let plays_checks = plays
        .iter()
        .enumerate()
        .map(|(index, role)| role.check(&core, name, index));

    Ok(quote! {
        impl #core::Model for #name {
            const TYPE_NAME: &'static str = #type_name;
        }

        impl #core::model::BoundTo<#core::model::TypeqlDb> for #name {}

        #entity

        impl #core::model::typeql::PlayerId<#name> for #id_type {}

        const _: () = {
            #(#checks)*
            #(#plays_checks)*
        };
    })
}

/// The `TypeqlEntity` impl of `name`: its type, with the roles `plays` lists, and its values
/// out and back in.
fn entity_impl(
    name: &syn::Ident,
    label: &str,
    fields: &[EntityField<'_>],
    id: &EntityField<'_>,
    plays: &proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let core = &core_path();
    let typeql = quote!(#core::model::typeql);
    let id_ident = id.ident;
    let id_type = &id.field.ty;
    let owns = fields.iter().map(|field| field.owns(core));
    let attributes = fields.iter().map(|field| field.attribute_type(core));
    let visits = fields
        .iter()
        .enumerate()
        .map(|(index, field)| field.visit(core, index));
    let takes = fields
        .iter()
        .enumerate()
        .map(|(index, field)| field.taken(core, index));

    quote! {
        impl #core::model::TypeqlEntity for #name {
            type Id = #id_type;

            fn id(&self) -> &Self::Id {
                &self.#id_ident
            }

            const TYPE: #typeql::EntityType = #typeql::EntityType {
                label: #label,
                sub: ::core::option::Option::None,
                is_abstract: false,
                owns: &[#(#owns),*],
                plays: #plays,
            };

            const ATTRIBUTES: &'static [#typeql::AttributeType] = &[#(#attributes),*];

            fn each_owned(&self, visit: &mut dyn ::core::ops::FnMut(&'static str, #typeql::Value)) {
                #(#visits)*
            }

            fn from_owned(
                mut owned: #typeql::OwnedValues,
            ) -> ::core::result::Result<Self, #typeql::DecodeRefusal> {
                ::core::result::Result::Ok(Self { #(#takes),* })
            }
        }
    }
}

/// What `#[entity(...)]` says on the struct.
#[derive(Default)]
struct EntityAttrs {
    /// The given label, kept as a literal for its span.
    name: Option<LitStr>,
    /// The roles the entity plays, in the order they are declared.
    plays: Vec<PlaysRole>,
}

impl EntityAttrs {
    fn take(&mut self, meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<()> {
        if meta.path.is_ident("name") {
            self.name = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("plays") {
            for role in PlaysRole::parse_all(meta)? {
                role.refuse_among(&self.plays)?;
                self.plays.push(role);
            }
        } else {
            return Err(meta.error(
                "unknown `#[entity(...)]` attribute; valid: name = \"…\", \
                 plays(Relation::role, …)",
            ));
        }
        Ok(())
    }
}

/// The `#[entity(name = "…")]` and every `#[entity(plays(Relation::role, …))]` on the struct.
fn parse_attrs(input: &DeriveInput) -> syn::Result<EntityAttrs> {
    let mut attrs = EntityAttrs::default();
    for attr in &input.attrs {
        if !attr.path().is_ident("entity") {
            continue;
        }
        attr.parse_nested_meta(|meta| attrs.take(&meta))?;
    }
    Ok(attrs)
}

/// The one field marked `#[entity(id)]`.
fn the_id<'f, 'a>(
    input: &DeriveInput,
    fields: &'f [EntityField<'a>],
) -> syn::Result<&'f EntityField<'a>> {
    let mut ids = fields.iter().filter(|field| field.id);
    let Some(id) = ids.next() else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "an entity is identified by one field: mark it `#[entity(id)]`",
        ));
    };
    if let Some(second) = ids.next() {
        return Err(syn::Error::new_spanned(
            second.ident,
            "an entity has one `#[entity(id)]`: TypeDB keys an instance by one attribute",
        ));
    }
    Ok(id)
}
