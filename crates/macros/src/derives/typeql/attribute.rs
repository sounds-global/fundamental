//! `#[derive(Attribute)]`: a newtype as one TypeDB attribute type, shared by every owner.

use proc_macro::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, LitStr, Type, parse_macro_input};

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
                sub: ::core::option::Option::None,
                is_abstract: false,
                value: #value_type,
                constraints: #constraints,
                independent: #independent,
            };
        }

        impl #typeql::OwnedField for #name {
            const VALUE_TYPE: #typeql::ValueType = #value_type;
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

        #regex_check
    })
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
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                attrs.name = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("independent") {
                attrs.independent = true;
            } else if !attrs.constraints.take(&meta)? {
                return Err(meta.error(
                    "unknown `#[attribute(...)]` attribute; valid: name = \"…\", independent, \
                     regex = \"…\", values(…), range(min = …, max = …)",
                ));
            }
            Ok(())
        })?;
    }
    Ok(attrs)
}
