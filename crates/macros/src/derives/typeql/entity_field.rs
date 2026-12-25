//! One owned field of a `#[derive(Entity)]` or `#[derive(Relation)]` struct: what it is stored
//! as, and the checks it needs.

use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};
use syn::ext::IdentExt as _;
use syn::spanned::Spanned as _;
use syn::{Field, Ident, LitStr};

use super::constraints::Constraints;
use super::field_shape::FieldShape;
use super::label::{checked_label, to_kebab_case};
use super::owner::Owner;
use super::sealed::{Beside, Encrypted, InTransition, Sealed};

/// A field an entity or a relation owns as an attribute, with what its `#[entity(...)]` or
/// `#[relation(...)]` says.
pub(super) struct EntityField<'a> {
    pub(super) ident: &'a Ident,
    pub(super) field: &'a Field,
    pub(super) shape: FieldShape<'a>,
    pub(super) id: bool,
    owner: Owner,
    unique: bool,
    name: Option<LitStr>,
    /// The label the owner's own attribute type for it had before it was renamed.
    was: Option<LitStr>,
    constraints: Constraints,
    /// The label of the attribute type the owner declares for it, when its type is a plain value.
    label: String,
    /// What `encrypted` says on it.
    encrypted: Option<Encrypted>,
    /// What `sealing` or `unsealing` says on it.
    transition: Option<InTransition>,
    /// How it is sealed, when its type is a secret or it is being decrypted in place.
    sealed: Option<Sealed>,
}

impl<'a> EntityField<'a> {
    /// Reads `field` of the `owner` labelled `owner_label`.
    pub(super) fn parse(field: &'a Field, owner_label: &str, owner: Owner) -> syn::Result<Self> {
        let ident = field.ident.as_ref().ok_or_else(|| {
            syn::Error::new_spanned(
                field,
                format!(
                    "{} can only be derived for a struct with named fields",
                    owner.derive()
                ),
            )
        })?;
        let mut parsed = Self {
            ident,
            field,
            shape: FieldShape::of(&field.ty)?,
            id: false,
            owner,
            unique: false,
            name: None,
            was: None,
            constraints: Constraints::default(),
            label: String::new(),
            encrypted: None,
            transition: None,
            sealed: None,
        };
        for attr in &field.attrs {
            if attr.path().is_ident(owner.attr()) {
                attr.parse_nested_meta(|meta| parsed.take(&meta))?;
            }
        }
        parsed.label = match &parsed.name {
            Some(given) => given.value(),
            None => format!(
                "{owner_label}-{}",
                to_kebab_case(&ident.unraw().to_string())
            ),
        };
        let span = parsed
            .name
            .as_ref()
            .map_or_else(|| ident.span(), LitStr::span);
        checked_label(&parsed.label, span)?;
        parsed.sealed = parsed.seal()?;
        parsed.check_id()?;
        Ok(parsed)
    }

    /// How the field is encrypted, when it is or is becoming so: what is declared beside it
    /// is held to what TypeDB can do with ciphertext.
    fn seal(&self) -> syn::Result<Option<Sealed>> {
        let beside = Beside {
            id: self.id,
            unique: self.unique,
            constrained: !self.constraints.is_empty(),
        };
        let sealed = Sealed::of(
            self.field,
            &self.shape,
            self.encrypted.as_ref(),
            self.transition.as_ref(),
            &beside,
        )?;
        if let (Some(_), Some(was)) = (&sealed, &self.was) {
            return Err(syn::Error::new(
                was.span(),
                format!(
                    "an encrypted field cannot be renamed with `was`: its ciphertext is bound to \
                     the attribute's label, so no stored value would decrypt under the new one. \
                     Keep the label with `name = \"{}\"`, or add a new field and move the \
                     secrets to it",
                    was.value()
                ),
            ));
        }
        Ok(sealed)
    }

    fn take(&mut self, meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<()> {
        if meta.path.is_ident("id") {
            self.id = true;
        } else if meta.path.is_ident("unique") {
            self.unique = true;
        } else if meta.path.is_ident("name") {
            self.name = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("was") {
            let was: LitStr = meta.value()?.parse()?;
            checked_label(&was.value(), was.span())?;
            self.was = Some(was);
        } else if meta.path.is_ident("encrypted") {
            self.encrypted = Some(Encrypted::parse(meta)?);
        } else if meta.path.is_ident("sealing") || meta.path.is_ident("unsealing") {
            if self.transition.is_some() {
                return Err(meta.error(
                    "a field goes one way at a time: `sealing` while it is being encrypted \
                     in place, or `unsealing` while it is being decrypted, once",
                ));
            }
            self.transition = Some(InTransition {
                span: meta.path.span(),
                sealing: meta.path.is_ident("sealing"),
            });
        } else if !self.constraints.take(meta)? {
            return Err(meta.error(format!(
                "unknown `#[{}(...)]` field attribute; valid: {}",
                self.owner.attr(),
                self.owner.field_attributes()
            )));
        }
        Ok(())
    }

    /// An id is exactly one value, and a key already: `unique` beside it says nothing.
    fn check_id(&self) -> syn::Result<()> {
        if !self.id {
            return Ok(());
        }
        if !matches!(self.shape, FieldShape::One(_)) {
            return Err(syn::Error::new_spanned(
                &self.field.ty,
                format!(
                    "{}'s id is exactly one value: it cannot be an `Option` or a set",
                    self.owner.noun()
                ),
            ));
        }
        if self.unique {
            return Err(syn::Error::new_spanned(
                self.ident,
                "an `id` is a key, which is unique already: remove `unique`",
            ));
        }
        Ok(())
    }

    /// The label of the attribute type the owner declares for the field, when its type is a
    /// plain value.
    pub(super) fn label(&self) -> &str {
        &self.label
    }

    /// Whether the field is encrypted: its type is a secret, stored as ciphertext, or it is
    /// being decrypted in place and some of its stored values still are.
    pub(super) const fn is_sealed(&self) -> bool {
        self.sealed.is_some()
    }

    /// The model's `SEALED`, of the labels the encrypted ones of `fields` are stored under;
    /// nothing when none is encrypted.
    pub(super) fn sealed_const(fields: &[Self]) -> Option<TokenStream> {
        let labels: Vec<&str> = fields
            .iter()
            .filter(|field| field.is_sealed())
            .map(Self::label)
            .collect();
        (!labels.is_empty())
            .then(|| quote!(const SEALED: &'static [&'static str] = &[#(#labels),*];))
    }

    fn owned_field(&self, core: &TokenStream) -> TokenStream {
        let value = self.shape.value();
        quote!(<#value as #core::model::typeql::OwnedField>)
    }

    /// The `AttributeType` this field is stored under: its type's shared one, or the owner's own.
    pub(super) fn attribute_type(&self, core: &TokenStream) -> TokenStream {
        if let Some(sealed) = &self.sealed {
            return sealed.attribute_type(core, &self.label);
        }
        let owned = self.owned_field(core);
        let label = &self.label;
        quote! {
            match #owned::SHARED {
                ::core::option::Option::Some(shared) => shared,
                ::core::option::Option::None => #core::model::typeql::AttributeType {
                    label: #label,
                    sub: ::core::option::Option::None,
                    is_abstract: false,
                    value: #owned::VALUE_TYPE,
                    constraints: &[],
                    independent: false,
                },
            }
        }
    }

    /// The supertypes of the attribute type this field is stored under: its type's shared
    /// one's, and none of the owner's own.
    pub(super) fn attribute_ancestors(&self, core: &TokenStream) -> TokenStream {
        if self.is_sealed() {
            return quote!(&[]);
        }
        let owned = self.owned_field(core);
        quote!(#owned::SHARED_ANCESTORS)
    }

    /// The label this field's attribute type had before it was renamed: what its type's shared
    /// one says, or what the field's own `was` does.
    pub(super) fn attribute_was(&self, core: &TokenStream) -> TokenStream {
        let owned = self.owned_field(core);
        let own = self.was.as_ref().map_or_else(
            || quote!(::core::option::Option::None),
            |was| quote!(::core::option::Option::Some(#was)),
        );
        if self.is_sealed() {
            return own;
        }
        quote! {
            match #owned::SHARED {
                ::core::option::Option::Some(_) => #owned::SHARED_WAS,
                ::core::option::Option::None => #own,
            }
        }
    }

    /// The `Owns` the owner declares for this field.
    pub(super) fn owns(&self, core: &TokenStream) -> TokenStream {
        let attribute = self.attribute_type(core);
        let cardinality = self.shape.cardinality(core);
        let key = self.id;
        let unique = self.id || self.unique;
        let constraints = self.constraints.tokens(core);
        quote! {
            #core::model::typeql::Owns {
                attribute: (#attribute).label,
                cardinality: #cardinality,
                key: #key,
                unique: #unique,
                constraints: #constraints,
            }
        }
    }

    /// The label `owns[index]` of the owner's type gives this field's attribute type.
    pub(super) fn label_at(&self, core: &TokenStream, index: usize) -> TokenStream {
        let model = self.owner.model_trait(core);
        quote!(<Self as #model>::TYPE.owns[#index].attribute)
    }

    /// The code that hands the field's plaintext to `each_sealed`'s `visit`, when it is the
    /// `index`th field of its owner and encrypted.
    pub(super) fn seal_visit(&self, core: &TokenStream, index: usize) -> Option<TokenStream> {
        let sealed = self.sealed.as_ref()?;
        sealed.visit(core, self.owner, index, (self.ident, &self.shape))
    }

    /// The code that hands the field itself to `each_sealed_field`'s `visit`, when it is the
    /// `index`th field of its owner and encrypted.
    pub(super) fn seal_field(&self, core: &TokenStream, index: usize) -> Option<TokenStream> {
        let sealed = self.sealed.as_ref()?;
        sealed.declared(core, self.owner, index)
    }

    /// The code that hands the field to `each_field_in_transition`'s `visit`, when it is the
    /// `index`th field of its owner and is being encrypted or decrypted in place.
    pub(super) fn transition_field(&self, core: &TokenStream, index: usize) -> Option<TokenStream> {
        let sealed = self.sealed.as_ref()?;
        sealed.in_transition(core, self.owner, index)
    }

    /// The statement that hands this field's values, under the label `owns[index]` gives it,
    /// to `visit`: none for an encrypted field, whose plaintext is no value. A field being
    /// decrypted in place is written as the plain value it holds.
    pub(super) fn visit(&self, core: &TokenStream, index: usize) -> TokenStream {
        let field = self.ident;
        let label = self.label_at(core, index);
        let to_value = quote!(#core::model::typeql::OwnedField::to_value);
        if self
            .sealed
            .as_ref()
            .is_some_and(|sealed| !sealed.writes_plain())
        {
            return TokenStream::new();
        }
        match self.shape {
            FieldShape::One(_) => quote!(visit(#label, #to_value(&self.#field));),
            FieldShape::Optional(_) => quote! {
                if let ::core::option::Option::Some(value) = &self.#field {
                    visit(#label, #to_value(value));
                }
            },
            FieldShape::Set(_) => quote! {
                for value in &self.#field {
                    visit(#label, #to_value(value));
                }
            },
        }
    }

    /// The field initialiser that takes this field's values from `owned`.
    pub(super) fn taken(&self, core: &TokenStream, index: usize) -> TokenStream {
        let field = self.ident;
        if let Some(sealed) = &self.sealed {
            return sealed.taken(core, self.owner, index, (field, &self.shape));
        }
        let label = self.label_at(core, index);
        let method = match self.shape {
            FieldShape::One(_) => quote!(one),
            FieldShape::Optional(_) => quote!(optional),
            FieldShape::Set(_) => quote!(set),
        };
        quote!(#field: owned.#method(#label)?)
    }

    /// The compile-time checks of what only the field's type can say.
    pub(super) fn checks(&self, core: &TokenStream, entity: &Ident) -> TokenStream {
        // An encrypted field's type is checked where it is sealed and opened: as a `Sealable`.
        if self.is_sealed() {
            return TokenStream::new();
        }
        let owned = self.owned_field(core);
        let value_type = quote!(#core::model::typeql::ValueType);
        let field = self.ident;
        let span = self.field.ty.span();
        let no_double = (self.id || self.unique).then(|| {
            let message = format!(
                "TypeDB cannot key or make unique a `double`: `{entity}::{field}` is one"
            );
            quote_spanned! {span=>
                ::core::assert!(!::core::matches!(#owned::VALUE_TYPE, #value_type::Double), #message);
            }
        });
        let string_regex = self.constraints.regex().map(|regex| {
            let message =
                format!("`regex` constrains a string, and `{entity}::{field}` does not hold one");
            quote_spanned! {regex.span()=>
                ::core::assert!(::core::matches!(#owned::VALUE_TYPE, #value_type::String), #message);
            }
        });
        let own_name = self.name.as_ref().map(|name| {
            let message = format!(
                "`name` names an attribute type of `{entity}`'s own, and `{entity}::{field}` is \
                 stored under its type's shared one: remove `name`"
            );
            quote_spanned! {name.span()=>
                ::core::assert!(#owned::SHARED.is_none(), #message);
            }
        });
        let concrete = {
            let message = format!(
                "`{entity}::{field}` is of an abstract attribute type, which has no values of \
                 its own: give the field the type of one of its subtypes"
            );
            quote_spanned! {span=>
                ::core::assert!(
                    match #owned::SHARED {
                        ::core::option::Option::Some(shared) => !shared.is_abstract,
                        ::core::option::Option::None => true,
                    },
                    #message
                );
            }
        };
        let own_was = self.was.as_ref().map(|was| {
            let message = format!(
                "`was` says what an attribute type of `{entity}`'s own was called, and \
                 `{entity}::{field}` is stored under its type's shared one: write \
                 `#[attribute(was = \"…\")]` on that type"
            );
            quote_spanned! {was.span()=>
                ::core::assert!(#owned::SHARED.is_none(), #message);
            }
        });
        quote!(#concrete #no_double #string_regex #own_name #own_was)
    }
}
