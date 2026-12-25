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
    /// Where `abstract` is written, when the type has no values of its own.
    is_abstract: Option<proc_macro2::Span>,
    /// The attribute newtype this one is a subtype of.
    sub: Option<Path>,
    /// The label the type had before it was renamed.
    was: Option<LitStr>,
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
    let is_abstract = attrs.is_abstract.is_some();
    let was = attrs.was.as_ref().map(|was| {
        quote! {
            const WAS: ::core::option::Option<&'static str> = ::core::option::Option::Some(#was);
        }
    });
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
        .map(|parent| sub_checks(name, parent, inner, attrs.is_abstract));
    let ancestors = attrs.sub.as_ref().map(|parent| ancestors(parent, &core));
    let owned_field = owned_field_impl(name, inner, &core);
    let constraints = attrs.constraints.tokens(&core);
    let value_type = quote!(<#inner as #typeql::AttributeValue>::VALUE_TYPE);
    let regex_check = regex_check(name, &attrs.constraints, &value_type, &typeql);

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

            #was
        }

        #owned_field
        #regex_check
        #sub_checks
    })
}

/// The compile-time check that a `regex` constrains a string: `value_type` is what `name` holds.
fn regex_check(
    name: &Ident,
    constraints: &Constraints,
    value_type: &proc_macro2::TokenStream,
    typeql: &proc_macro2::TokenStream,
) -> Option<proc_macro2::TokenStream> {
    let regex = constraints.regex()?;
    let message = format!("`regex` constrains a string, and `{name}` does not hold one");
    Some(quote::quote_spanned! {regex.span()=>
        const _: () = ::core::assert!(
            ::core::matches!(#value_type, #typeql::ValueType::String),
            #message
        );
    })
}

/// The `OwnedField` impl of the newtype `name` over `inner`: a field of it is stored under its
/// one shared attribute type. With it, what makes the newtype behave in a typed query as
/// `inner` does: it is ordered, text and a number when `inner` is, and a comparison with a
/// field that holds it takes an `inner` too.
fn owned_field_impl(
    name: &Ident,
    inner: &Type,
    core: &proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let typeql = quote!(#core::model::typeql);
    let operand = quote!(#typeql::query::Operand<#name>);
    let to_value = quote!(#typeql::AttributeValue::to_value);
    let is_string = matches!(inner, Type::Path(path) if path.path.is_ident("String"));
    let str_operand = is_string.then(|| {
        quote! {
            impl #operand for &str {
                fn into_value(self) -> #typeql::Value {
                    #typeql::Value::String(::core::convert::Into::into(self))
                }
            }
        }
    });
    quote! {
        impl #typeql::ValueNewtype for #name {
            type Inner = #inner;
        }

        impl #operand for #inner {
            fn into_value(self) -> #typeql::Value {
                #to_value(&self)
            }
        }

        impl #operand for &#inner {
            fn into_value(self) -> #typeql::Value {
                #to_value(self)
            }
        }

        #str_operand

        impl #typeql::OwnedField for #name {
            const VALUE_TYPE: #typeql::ValueType =
                <#inner as #typeql::AttributeValue>::VALUE_TYPE;
            const SHARED: ::core::option::Option<#typeql::AttributeType> =
                ::core::option::Option::Some(<Self as #core::model::TypeqlAttribute>::TYPE);
            const SHARED_ANCESTORS: &'static [#typeql::AttributeType] =
                <Self as #core::model::TypeqlAttribute>::ANCESTORS;
            const SHARED_WAS: ::core::option::Option<&'static str> =
                <Self as #core::model::TypeqlAttribute>::WAS;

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

/// The compile-time checks of a subtype `name` of `parent`: an abstract one has an abstract
/// supertype, and both hold the value type of `inner`.
///
/// A concrete attribute type has subtypes too: TypeDB asks for an abstract supertype of an
/// abstract type only.
fn sub_checks(
    name: &Ident,
    parent: &Path,
    inner: &Type,
    is_abstract: Option<proc_macro2::Span>,
) -> proc_macro2::TokenStream {
    let core = &core_path();
    let written = quote!(#parent).to_string().replace(' ', "");
    let parent_type = quote!(<#parent as #core::model::TypeqlAttribute>::TYPE);
    let value_type = quote!(<#inner as #core::model::typeql::AttributeValue>::VALUE_TYPE);
    let concrete = format!(
        "`{name}` is abstract and its supertype `{written}` is not: TypeDB has no abstract \
         subtype of a concrete type. Mark `{written}` `#[attribute(abstract)]` too, or remove \
         `abstract` from `{name}`"
    );
    let other_value = format!(
        "`{name}` holds another value type than its supertype `{written}`: an attribute subtype \
         holds what its supertype does. Give `{name}` the inner type of `{written}`"
    );
    let abstract_check = is_abstract.map(|at| {
        quote_spanned! {at=>
            const _: () = ::core::assert!(#parent_type.is_abstract, #concrete);
        }
    });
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
            self.is_abstract = Some(meta.path.span());
        } else if meta.path.is_ident("was") {
            let was: LitStr = meta.value()?.parse()?;
            checked_label(&was.value(), was.span())?;
            self.was = Some(was);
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
                "unknown `#[attribute(...)]` attribute; valid: name = \"…\", was = \"…\", \
                 independent, abstract, sub(Supertype), regex = \"…\", values(…), \
                 range(min = …, max = …)",
            ));
        }
        Ok(())
    }
}
