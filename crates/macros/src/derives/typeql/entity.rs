//! `#[derive(Entity)]`: a struct as a TypeDB entity type.

use proc_macro::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, FieldsNamed, LitStr, parse_macro_input};

use super::entity_field::EntityField;
use super::label::{checked_label, to_kebab_case};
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
    let named = named_fields(input)?;

    let given = parse_name(input)?;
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
        .map(|field| EntityField::parse(field, &label))
        .collect::<syn::Result<Vec<_>>>()?;
    let id = the_id(input, &fields)?;

    let core = core_path();
    let type_name = name.to_string();
    let entity = entity_impl(name, &label, &fields, id, &core);
    let checks = fields.iter().map(|field| field.checks(&core, name));

    Ok(quote! {
        impl #core::Model for #name {
            const TYPE_NAME: &'static str = #type_name;
        }

        impl #core::model::BoundTo<#core::model::TypeqlDb> for #name {}

        #entity

        const _: () = {
            #(#checks)*
        };
    })
}

/// The `TypeqlEntity` impl of `name`: its type, and its values out and back in.
fn entity_impl(
    name: &syn::Ident,
    label: &str,
    fields: &[EntityField<'_>],
    id: &EntityField<'_>,
    core: &proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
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
                plays: &[],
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

/// The named fields of a struct with no generics, which is what an entity is.
fn named_fields(input: &DeriveInput) -> syn::Result<&FieldsNamed> {
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "Entity cannot be derived for a generic type; an entity type is one fixed type",
        ));
    }
    match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(named) => Ok(named),
            _ => Err(syn::Error::new_spanned(
                &input.ident,
                "Entity can only be derived for a struct with named fields",
            )),
        },
        _ => Err(syn::Error::new_spanned(
            &input.ident,
            "Entity can only be derived for a struct with named fields",
        )),
    }
}

/// An optional `#[entity(name = "…")]` on the struct, kept as a literal for its span.
fn parse_name(input: &DeriveInput) -> syn::Result<Option<LitStr>> {
    let mut name = None;
    for attr in &input.attrs {
        if !attr.path().is_ident("entity") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                name = Some(meta.value()?.parse()?);
                Ok(())
            } else {
                Err(meta.error("unknown `#[entity(...)]` attribute; valid: name = \"…\""))
            }
        })?;
    }
    Ok(name)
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
