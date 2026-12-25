//! `#[derive(Relation)]`: a struct as a TypeDB relation type.

use proc_macro::TokenStream;
use quote::quote;
use syn::{DeriveInput, LitStr, parse_macro_input};

use super::entity_field::EntityField;
use super::label::{checked_label, to_kebab_case};
use super::owner::Owner;
use super::role_field::RoleField;
use crate::derives::core_path;

pub(crate) fn derive(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand(&input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// The fields of a relation: the roles it relates and the attributes it owns, each in field
/// order.
struct Parts<'a> {
    roles: Vec<RoleField<'a>>,
    owned: Vec<EntityField<'a>>,
}

fn expand(input: &DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let name = &input.ident;
    let named = Owner::Relation.named_fields(input)?;

    let given = parse_name(input)?;
    let label = match &given {
        Some(given) => given.value(),
        None => to_kebab_case(&name.to_string()),
    };
    checked_label(
        &label,
        given.as_ref().map_or_else(|| name.span(), LitStr::span),
    )?;

    let mut parts = Parts {
        roles: Vec::new(),
        owned: Vec::new(),
    };
    for field in &named.named {
        if RoleField::is_role(field) {
            parts.roles.push(RoleField::parse(field)?);
        } else {
            let owned = EntityField::parse(field, &label, Owner::Relation)?;
            parts.owned.push(owned);
        }
    }
    check_roles(input, &parts.roles)?;
    let key = the_key(&parts.owned)?;

    let core = core_path();
    let type_name = name.to_string();
    let relation = relation_impl(name, &label, &parts, key, &core);
    let role_checks = parts
        .roles
        .iter()
        .map(|role| role.checks(&core, name, &label));
    let owned_checks = parts.owned.iter().map(|field| field.checks(&core, name));

    Ok(quote! {
        impl #core::Model for #name {
            const TYPE_NAME: &'static str = #type_name;
        }

        impl #core::model::BoundTo<#core::model::TypeqlDb> for #name {}

        #relation

        const _: () = {
            #(#role_checks)*
            #(#owned_checks)*
        };
    })
}

/// The `TypeqlRelation` impl of `name`: its type, and its players and values out and back in.
fn relation_impl(
    name: &syn::Ident,
    label: &str,
    parts: &Parts<'_>,
    key: Option<usize>,
    core: &proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let typeql = quote!(#core::model::typeql);
    let relation_type = type_tokens(label, parts, core);
    let attributes = parts.owned.iter().map(|field| field.attribute_type(core));
    let role_fields = parts.roles.iter().map(RoleField::field_name);
    let players = parts.roles.iter().map(|role| role.player(core));
    let key = key.map_or_else(
        || quote!(::core::option::Option::None),
        |index| {
            let label = parts.owned[index].label_at(core, index);
            quote!(::core::option::Option::Some(#label))
        },
    );
    let values = values_impl(parts, core);

    quote! {
        impl #core::model::TypeqlRelation for #name {
            const TYPE: #typeql::RelationType = #relation_type;

            const ATTRIBUTES: &'static [#typeql::AttributeType] = &[#(#attributes),*];

            const ROLE_FIELDS: &'static [&'static str] = &[#(#role_fields),*];

            const PLAYERS: &'static [#typeql::RolePlayer] = &[#(#players),*];

            const KEY: ::core::option::Option<&'static str> = #key;

            #values
        }
    }
}

/// The `RelationType` of the relation labelled `label`: its roles, then what it owns.
fn type_tokens(
    label: &str,
    parts: &Parts<'_>,
    core: &proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let relates = parts.roles.iter().map(|role| role.role(core));
    let owns = parts.owned.iter().map(|field| field.owns(core));
    quote! {
        #core::model::typeql::RelationType {
            label: #label,
            sub: ::core::option::Option::None,
            is_abstract: false,
            relates: &[#(#relates),*],
            owns: &[#(#owns),*],
            plays: &[],
        }
    }
}

/// The methods that hand a relation's players and values out, and build it of them.
fn values_impl(parts: &Parts<'_>, core: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    let typeql = quote!(#core::model::typeql);
    let player_visits = parts.roles.iter().map(|role| role.visit(core));
    let owned_visits = parts
        .owned
        .iter()
        .enumerate()
        .map(|(index, field)| field.visit(core, index));
    let players_taken = parts.roles.iter().map(RoleField::taken);
    let owned_taken = parts
        .owned
        .iter()
        .enumerate()
        .map(|(index, field)| field.taken(core, index));
    // A relation that owns nothing never reads `owned`, nor calls its `visit`.
    let (owned, visit) = if parts.owned.is_empty() {
        (quote!(_owned), quote!(_visit))
    } else {
        (quote!(mut owned), quote!(visit))
    };

    quote! {
        fn each_player(&self, visit: &mut dyn ::core::ops::FnMut(&'static str, #typeql::Value)) {
            #(#player_visits)*
        }

        fn each_owned(&self, #visit: &mut dyn ::core::ops::FnMut(&'static str, #typeql::Value)) {
            #(#owned_visits)*
        }

        fn from_parts(
            mut players: #typeql::RolePlayers,
            #owned: #typeql::OwnedValues,
        ) -> ::core::result::Result<Self, #typeql::DecodeRefusal> {
            ::core::result::Result::Ok(Self { #(#players_taken,)* #(#owned_taken),* })
        }
    }
}

/// An optional `#[relation(name = "…")]` on the struct, kept as a literal for its span.
fn parse_name(input: &DeriveInput) -> syn::Result<Option<LitStr>> {
    let mut name = None;
    for attr in &input.attrs {
        if !attr.path().is_ident("relation") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                name = Some(meta.value()?.parse()?);
                Ok(())
            } else {
                Err(meta.error("unknown `#[relation(...)]` attribute; valid: name = \"…\""))
            }
        })?;
    }
    Ok(name)
}

/// A relation relates at least one role, and no two under one name.
fn check_roles(input: &DeriveInput, roles: &[RoleField<'_>]) -> syn::Result<()> {
    if roles.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "a relation relates at least one role: mark each field that holds a player's id \
             `#[relation(role(Player))]`, naming the entity that plays it",
        ));
    }
    for (index, role) in roles.iter().enumerate() {
        let (name, span) = role.name();
        if roles[..index]
            .iter()
            .any(|earlier| earlier.name().0 == name)
        {
            return Err(syn::Error::new(
                span,
                format!(
                    "two roles of one relation are named `{name}`: name one of them with \
                     `#[relation(role(Player), name = \"…\")]`"
                ),
            ));
        }
    }
    Ok(())
}

/// The index, among the owned fields, of the one marked `#[relation(id)]`, if there is one.
fn the_key(owned: &[EntityField<'_>]) -> syn::Result<Option<usize>> {
    let mut ids = owned.iter().enumerate().filter(|(_, field)| field.id);
    let key = ids.next().map(|(index, _)| index);
    if let Some((_, second)) = ids.next() {
        return Err(syn::Error::new_spanned(
            second.ident,
            "a relation has at most one `#[relation(id)]`: TypeDB keys an instance by one \
             attribute",
        ));
    }
    Ok(key)
}
