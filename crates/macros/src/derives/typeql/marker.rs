//! The soft-delete marker a `#[derive(Entity)]` or `#[derive(Relation)]` struct declares with
//! `soft_delete`: an optional attribute of the type's own, which holds when an instance was
//! deleted.

use proc_macro2::{Span, TokenStream};
use quote::{quote, quote_spanned};

use super::entity_field::EntityField;
use super::label::checked_label;
use super::owner::Owner;
use super::super_field::SuperField;

/// The marker attribute type of a soft-deletable type, declared where `soft_delete` is written.
pub(super) struct Marker {
    label: String,
    span: Span,
}

impl Marker {
    /// The marker of the type labelled `owner_label`, which says `soft_delete` at `span`: its
    /// label is `<owner>-deleted-at`. Refused when a field of `fields` is stored under it.
    pub(super) fn of(
        owner_label: &str,
        span: Span,
        fields: &[EntityField<'_>],
        owner: Owner,
    ) -> syn::Result<Self> {
        let label = format!("{owner_label}-deleted-at");
        checked_label(&label, span)?;
        if let Some(field) = fields.iter().find(|field| field.label() == label) {
            return Err(syn::Error::new_spanned(
                field.ident,
                format!(
                    "`soft_delete` declares the attribute type `{label}` itself, to hold when \
                     {} was deleted, and `{}` would be stored under it too: remove the field, or \
                     give it another `name`",
                    owner.noun(),
                    field.ident
                ),
            ));
        }
        Ok(Self { label, span })
    }

    /// The marker's attribute type: a `datetime-tz` of the owner's own.
    pub(super) fn attribute_type(&self, core: &TokenStream) -> TokenStream {
        let label = &self.label;
        quote! {
            #core::model::typeql::AttributeType {
                label: #label,
                sub: ::core::option::Option::None,
                is_abstract: false,
                value: #core::model::typeql::ValueType::DatetimeTz,
                constraints: &[],
                independent: false,
            }
        }
    }

    /// The ownership of the marker: none or one.
    pub(super) fn owns(&self, core: &TokenStream) -> TokenStream {
        let label = &self.label;
        quote! {
            #core::model::typeql::Owns {
                attribute: #label,
                cardinality: #core::model::typeql::Cardinality::OPTIONAL,
                key: false,
                unique: false,
                constraints: &[],
            }
        }
    }

    /// The compile-time check of a subtype `name` of `parent` that says `soft_delete`: its
    /// supertype does not already.
    pub(super) fn sub_check(
        &self,
        core: &TokenStream,
        name: &syn::Ident,
        parent: &SuperField<'_>,
    ) -> TokenStream {
        let above = parent.model(core);
        let message = format!(
            "`{name}` is soft-deletable already, as its supertype `{}` is: remove `soft_delete`",
            parent.written()
        );
        quote_spanned! {self.span=>
            ::core::assert!(#above::SOFT_DELETE.marker().is_none(), #message);
        }
    }
}

/// The model's `SOFT_DELETE`: its own `marker`, the markers of the `players` of its roles, each
/// an `Option<&str>`, and what its `parent` says.
pub(super) fn soft_delete_const(
    core: &TokenStream,
    marker: Option<&Marker>,
    players: &[TokenStream],
    parent: Option<&SuperField<'_>>,
) -> TokenStream {
    let none = quote!(::core::option::Option::None);
    let own = marker.map_or_else(
        || none.clone(),
        |marker| {
            let label = &marker.label;
            quote!(::core::option::Option::Some(#label))
        },
    );
    let inherited = parent.map_or(none, |parent| {
        let above = parent.model(core);
        quote!(::core::option::Option::Some(&#above::SOFT_DELETE))
    });
    quote! {
        const SOFT_DELETE: #core::model::typeql::SoftDelete = #core::model::typeql::SoftDelete {
            own: #own,
            players: &[#(#players),*],
            inherited: #inherited,
        };
    }
}
