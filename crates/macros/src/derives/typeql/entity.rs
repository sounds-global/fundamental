//! `#[derive(Entity)]`: a struct as a TypeDB entity type.

use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::quote;
use syn::spanned::Spanned as _;
use syn::{DeriveInput, LitStr, parse_macro_input};

use super::declared::Declared;
use super::entity_field::EntityField;
use super::handle::Lineage;
use super::label::{checked_label, to_kebab_case};
use super::owner::Owner;
use super::plays_role::PlaysRole;
use super::super_field::SuperField;
use crate::derives::core_path;

pub(crate) fn derive(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand(&input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// What identifies an instance: a field of the entity's own, or its supertype's id.
enum Identity<'f, 'a> {
    /// The field marked `#[entity(id)]`.
    Own(&'f EntityField<'a>),
    /// The id of the supertype the `#[entity(sub)]` field embeds.
    Inherited(SuperField<'a>),
}

impl<'a> Identity<'_, 'a> {
    /// The embedded supertype, when the entity is a subtype.
    const fn parent(&self) -> Option<&SuperField<'a>> {
        match self {
            Self::Own(_) => None,
            Self::Inherited(parent) => Some(parent),
        }
    }

    /// The type of the entity's id.
    fn id_type(&self, core: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
        match self {
            Self::Own(id) => {
                let ty = &id.field.ty;
                quote!(#ty)
            }
            Self::Inherited(parent) => {
                let model = parent.model(core);
                quote!(#model::Id)
            }
        }
    }

    /// The expression that borrows the id of `self`.
    fn id(&self, core: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
        match self {
            Self::Own(id) => {
                let field = id.ident;
                quote!(&self.#field)
            }
            Self::Inherited(parent) => {
                let field = parent.ident;
                quote!(#core::model::TypeqlEntity::id(&self.#field))
            }
        }
    }
}

fn expand(input: &DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let name = &input.ident;
    let named = Owner::Entity.named_fields(input)?;

    let attrs = parse_attrs(input)?;
    let label = match &attrs.name {
        Some(given) => given.value(),
        None => to_kebab_case(&name.to_string()),
    };
    let label_span = attrs
        .name
        .as_ref()
        .map_or_else(|| name.span(), LitStr::span);
    checked_label(&label, label_span)?;

    let (parent, own) = SuperField::split(named, Owner::Entity)?;
    let fields = own
        .into_iter()
        .map(|field| EntityField::parse(field, &label, Owner::Entity))
        .collect::<syn::Result<Vec<_>>>()?;
    let identity = the_identity(input, parent, &fields)?;

    let core = core_path();
    let type_name = name.to_string();
    let id_type = identity.id_type(&core);
    let entity = entity_impl(name, &label, &fields, &identity, &attrs);
    let checks = fields.iter().map(|field| field.checks(&core, name));
    let plays_checks = attrs
        .plays
        .iter()
        .enumerate()
        .map(|(index, role)| role.check(&core, name, index));
    let sub_checks = identity
        .parent()
        .map(|parent| sub_checks(name, parent, &fields, attrs.is_abstract));
    let lineage = Lineage {
        parent: identity.parent(),
        is_abstract: attrs.is_abstract.is_some(),
    };
    let handle = super::handle::entity(input, &fields, &attrs.plays, &lineage)?;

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
            #sub_checks
        };

        #handle
    })
}

/// The compile-time checks of a subtype `name` of `parent`: an abstract one has an abstract
/// supertype, and none of `fields` is stored under an attribute type it already inherits.
fn sub_checks(
    name: &syn::Ident,
    parent: &SuperField<'_>,
    fields: &[EntityField<'_>],
    is_abstract: Option<Span>,
) -> proc_macro2::TokenStream {
    let core = &core_path();
    let model = quote!(<#name as #core::model::TypeqlEntity>);
    let abstract_check = is_abstract.map(|at| parent.abstract_check(core, name, at));
    let inherited = fields.iter().enumerate().map(|(index, field)| {
        let message = format!(
            "`{name}::{}` is stored under an attribute type a supertype of `{name}` owns \
             already, and `{name}` inherits it: remove the field, or give it another type or \
             `name`",
            field.ident
        );
        quote::quote_spanned! {field.field.ty.span()=>
            ::core::assert!(
                #core::model::typeql::EntityType::owner_among(
                    #model::ANCESTORS,
                    #model::TYPE.owns[#index].attribute,
                )
                .is_none(),
                #message
            );
        }
    });
    quote!(#abstract_check #(#inherited)*)
}

/// The `TypeqlEntity` impl of `name`: its type, and its values out and back in.
fn entity_impl(
    name: &syn::Ident,
    label: &str,
    fields: &[EntityField<'_>],
    identity: &Identity<'_, '_>,
    attrs: &EntityAttrs,
) -> proc_macro2::TokenStream {
    let core = &core_path();
    let typeql = quote!(#core::model::typeql);
    let id_type = identity.id_type(core);
    let id = identity.id(core);
    let parent = identity.parent();
    let sub = SuperField::sub(parent, core);
    let ancestors = parent.map(|parent| parent.ancestors(core));
    let is_abstract = attrs.is_abstract.is_some();
    let owns = fields.iter().map(|field| field.owns(core));
    let played = attrs.plays.iter().map(|role| role.plays(core, name));
    let attributes = fields.iter().map(|field| field.attribute_type(core));
    let attribute_ancestors = fields.iter().map(|field| field.attribute_ancestors(core));
    let were: Vec<_> = fields
        .iter()
        .map(|field| field.attribute_was(core))
        .collect();
    let changes = attrs.declared.changes(core, &were, &[]);
    let domain = attrs.declared.domain(core);
    let values = values_impl(fields, parent, core);

    quote! {
        impl #core::model::TypeqlEntity for #name {
            type Id = #id_type;

            fn id(&self) -> &Self::Id {
                #id
            }

            const TYPE: #typeql::EntityType = #typeql::EntityType {
                label: #label,
                sub: #sub,
                is_abstract: #is_abstract,
                owns: &[#(#owns),*],
                plays: &[#(#played),*],
            };

            #ancestors

            const ATTRIBUTES: &'static [#typeql::AttributeType] = &[#(#attributes),*];

            const ATTRIBUTE_ANCESTORS: &'static [&'static [#typeql::AttributeType]] =
                &[#(#attribute_ancestors),*];

            #changes

            #domain

            #values
        }
    }
}

/// The methods that hand an entity's values out, and build it of them: its supertype's, when
/// it embeds one as `parent`, and those of its own `fields`.
fn values_impl(
    fields: &[EntityField<'_>],
    parent: Option<&SuperField<'_>>,
    core: &proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let typeql = quote!(#core::model::typeql);
    let visits = fields
        .iter()
        .enumerate()
        .map(|(index, field)| field.visit(core, index));
    let takes = fields
        .iter()
        .enumerate()
        .map(|(index, field)| field.taken(core, index));
    let parent_visit = parent.map(|parent| {
        let field = parent.ident;
        quote!(#core::model::TypeqlEntity::each_owned(&self.#field, visit);)
    });
    let parent_taken = parent.map(|parent| {
        let field = parent.ident;
        let model = parent.model(core);
        quote!(#field: #model::from_owned(owned)?,)
    });

    quote! {
        fn each_owned(&self, visit: &mut dyn ::core::ops::FnMut(&'static str, #typeql::Value)) {
            #parent_visit
            #(#visits)*
        }

        fn from_owned(
            owned: &mut #typeql::OwnedValues,
        ) -> ::core::result::Result<Self, #typeql::DecodeRefusal> {
            ::core::result::Result::Ok(Self { #parent_taken #(#takes),* })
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
    /// Where `abstract` is written, when the type has no instances of its own.
    is_abstract: Option<Span>,
    /// The connection it is stored through, and what was renamed or retired.
    declared: Declared,
}

impl EntityAttrs {
    fn take(&mut self, meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<()> {
        if meta.path.is_ident("name") {
            self.name = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("abstract") {
            self.is_abstract = Some(meta.path.span());
        } else if meta.path.is_ident("plays") {
            for role in PlaysRole::parse_all(meta)? {
                role.refuse_among(&self.plays)?;
                self.plays.push(role);
            }
        } else if !self.declared.take(meta, Owner::Entity)? {
            return Err(meta.error(
                "unknown `#[entity(...)]` attribute; valid: name = \"…\", abstract, \
                 plays(Relation::role, Relation::role as traversal, …), domain = \"…\", \
                 connection = Type, was = \"…\", retired(owns = […])",
            ));
        }
        Ok(())
    }
}

/// The `#[entity(name = "…")]`, `#[entity(abstract)]` and every
/// `#[entity(plays(Relation::role, …))]` on the struct.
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

/// What identifies the entity: the one field marked `#[entity(id)]`, or the supertype `parent`
/// embeds, beside which the entity has no id of its own.
fn the_identity<'f, 'a>(
    input: &DeriveInput,
    parent: Option<SuperField<'a>>,
    fields: &'f [EntityField<'a>],
) -> syn::Result<Identity<'f, 'a>> {
    let mut ids = fields.iter().filter(|field| field.id);
    if let Some(parent) = parent {
        if let Some(id) = ids.next() {
            return Err(syn::Error::new_spanned(
                id.ident,
                format!(
                    "a subtype is identified by its supertype's id, and `{name}` embeds \
                     `{parent}` as `{field}`: remove `#[entity(id)]` from `{id}`",
                    name = input.ident,
                    parent = parent.written(),
                    field = parent.ident,
                    id = id.ident,
                ),
            ));
        }
        return Ok(Identity::Inherited(parent));
    }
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
    Ok(Identity::Own(id))
}
