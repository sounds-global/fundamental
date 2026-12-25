//! `#[derive(Attribute)]`: a newtype as one TypeDB attribute type, shared by every owner.

use proc_macro::TokenStream;
use quote::{quote, quote_spanned};
use syn::spanned::Spanned as _;
use syn::{Data, DeriveInput, Fields, Ident, LitStr, Path, Type, parenthesized, parse_macro_input};

use super::constraints::Constraints;
use super::label::{checked_label, to_kebab_case};
use crate::derives::core_path;

pub(crate) fn derive(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand(&input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// What `#[attribute(...)]` says.
#[derive(Default)]
struct AttributeAttrs {
    name: Option<LitStr>,
    independent: bool,
    is_abstract: bool,
    /// The attribute newtype this one is a subtype of.
    sub: Option<Path>,
    constraints: Constraints,
}

fn expand(input: &DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let name = &input.ident;
    let inner = inner_type(input)?;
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

    let core = core_path();
    let typeql = quote!(#core::model::typeql);
    let independent = attrs.independent;
    let is_abstract = attrs.is_abstract;
    let sub = attrs.sub.as_ref().map_or_else(
        || quote!(::core::option::Option::None),
        |parent| {
            quote! {
                ::core::option::Option::Some(<#parent as #core::model::TypeqlAttribute>::TYPE.label)
            }
        },
    );
    let sub_checks = attrs
        .sub
        .as_ref()
        .map(|parent| sub_checks(name, parent, inner, &core));
    let ancestors = attrs.sub.as_ref().map(|parent| ancestors(parent, &core));
    let owned_field = owned_field_impl(name, inner, &core);
    let constraints = attrs.constraints.tokens(&core);
    let value_type = quote!(<#inner as #typeql::AttributeValue>::VALUE_TYPE);
    let regex_check = attrs.constraints.regex().map(|regex| {
        let message = format!("`regex` constrains a string, and `{name}` does not hold one");
        quote::quote_spanned! {regex.span()=>
            const _: () = ::core::assert!(
                ::core::matches!(#value_type, #typeql::ValueType::String),
                #message
            );
        }
    });

    Ok(quote! {
        impl #core::model::TypeqlAttribute for #name {
            const TYPE: #typeql::AttributeType = #typeql::AttributeType {
                label: #label,
                sub: #sub,
                is_abstract: #is_abstract,
                value: #value_type,
                constraints: #constraints,
                independent: #independent,
            };

            #ancestors
        }

        #owned_field
        #regex_check
        #sub_checks
    })
}

/// The `OwnedField` impl of the newtype `name` over `inner`: a field of it is stored under its
/// one shared attribute type.
fn owned_field_impl(
    name: &Ident,
    inner: &Type,
    core: &proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let typeql = quote!(#core::model::typeql);
    quote! {
        impl #typeql::OwnedField for #name {
            const VALUE_TYPE: #typeql::ValueType =
                <#inner as #typeql::AttributeValue>::VALUE_TYPE;
            const SHARED: ::core::option::Option<#typeql::AttributeType> =
                ::core::option::Option::Some(<Self as #core::model::TypeqlAttribute>::TYPE);

            fn to_value(&self) -> #typeql::Value {
                #typeql::AttributeValue::to_value(&self.0)
            }

            fn from_value(
                value: #typeql::Value,
            ) -> ::core::result::Result<Self, #typeql::ValueRefusal> {
                <#inner as #typeql::AttributeValue>::from_value(value).map(Self)
            }
        }
    }
}

/// The `ANCESTORS` of a subtype of `parent`: that type, then its own.
fn ancestors(parent: &Path, core: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    let typeql = quote!(#core::model::typeql);
    let above = quote!(<#parent as #core::model::TypeqlAttribute>);
    quote! {
        const ANCESTORS: &'static [#typeql::AttributeType] =
            &#typeql::AttributeType::lineage::<{ #above::ANCESTORS.len() + 1 }>(
                #above::TYPE,
                #above::ANCESTORS,
            );
    }
}

/// The compile-time checks of a subtype `name` of `parent`: the supertype is abstract, and both
/// hold the value type of `inner`.
fn sub_checks(
    name: &Ident,
    parent: &Path,
    inner: &Type,
    core: &proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let written = quote!(#parent).to_string().replace(' ', "");
    let parent_type = quote!(<#parent as #core::model::TypeqlAttribute>::TYPE);
    let value_type = quote!(<#inner as #core::model::typeql::AttributeValue>::VALUE_TYPE);
    let concrete = format!(
        "`{written}` is not abstract, and TypeDB gives subtypes to an abstract attribute type \
         only: mark `{written}` `#[attribute(abstract)]`, or remove `sub({written})` from \
         `{name}`"
    );
    let other_value = format!(
        "`{name}` holds another value type than its supertype `{written}`: an attribute subtype \
         holds what its supertype does. Give `{name}` the inner type of `{written}`"
    );
    let abstract_check = quote_spanned! {parent.span()=>
        const _: () = ::core::assert!(#parent_type.is_abstract, #concrete);
    };
    let value_check = quote_spanned! {inner.span()=>
        const _: () = ::core::assert!(#parent_type.value.same_as(#value_type), #other_value);
    };
    quote!(#abstract_check #value_check)
}

/// The one field of a newtype, which is the attribute's value.
fn inner_type(input: &DeriveInput) -> syn::Result<&Type> {
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "Attribute cannot be derived for a generic type; an attribute type holds one value type",
        ));
    }
    let refusal = || {
        syn::Error::new_spanned(
            &input.ident,
            "Attribute can only be derived for a newtype over the attribute's value \
             (e.g. `struct Email(String);`)",
        )
    };
    let Data::Struct(data) = &input.data else {
        return Err(refusal());
    };
    let Fields::Unnamed(fields) = &data.fields else {
        return Err(refusal());
    };
    let mut fields = fields.unnamed.iter();
    match (fields.next(), fields.next()) {
        (Some(field), None) => Ok(&field.ty),
        _ => Err(refusal()),
    }
}

fn parse_attrs(input: &DeriveInput) -> syn::Result<AttributeAttrs> {
    let mut attrs = AttributeAttrs::default();
    for attr in &input.attrs {
        if !attr.path().is_ident("attribute") {
            continue;
        }
        attr.parse_nested_meta(|meta| attrs.take(&meta))?;
    }
    Ok(attrs)
}

impl AttributeAttrs {
    fn take(&mut self, meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<()> {
        if meta.path.is_ident("name") {
            self.name = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("independent") {
            self.independent = true;
        } else if meta.path.is_ident("abstract") {
            self.is_abstract = true;
        } else if meta.path.is_ident("sub") {
            if self.sub.is_some() {
                return Err(
                    meta.error("an attribute type has one supertype: remove this second `sub(…)`")
                );
            }
            let content;
            parenthesized!(content in meta.input);
            self.sub = Some(content.parse()?);
        } else if !self.constraints.take(meta)? {
            return Err(meta.error(
                "unknown `#[attribute(...)]` attribute; valid: name = \"…\", independent, \
                 abstract, sub(Supertype), regex = \"…\", values(…), range(min = …, max = …)",
            ));
        }
        Ok(())
    }
}
