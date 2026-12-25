//! The field of a `#[derive(Entity)]` or `#[derive(Relation)]` struct that embeds the model of
//! the type's supertype.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Field, FieldsNamed, Ident, Type};

use super::field_shape::FieldShape;
use super::owner::Owner;

/// A field marked `#[entity(sub)]` or `#[relation(sub)]`: it holds the supertype's model, whose
/// fields the subtype inherits.
pub(super) struct SuperField<'a> {
    pub(super) ident: &'a Ident,
    ty: &'a Type,
    owner: Owner,
}

impl<'a> SuperField<'a> {
    /// Splits the fields of an `owner` into the one that embeds its supertype, if there is
    /// one, and the others.
    pub(super) fn split(
        named: &'a FieldsNamed,
        owner: Owner,
    ) -> syn::Result<(Option<Self>, Vec<&'a Field>)> {
        let mut parent = None;
        let mut own = Vec::new();
        for field in &named.named {
            if !owner.says(field, "sub") {
                own.push(field);
                continue;
            }
            let embedded = Self::parse(field, owner)?;
            if parent.is_some() {
                return Err(syn::Error::new_spanned(
                    embedded.ident,
                    format!(
                        "{noun} has one supertype, and `{field}` is a second `#[{attr}(sub)]`: \
                         a TypeDB type is a subtype of one type. Keep one, and make the other \
                         its supertype if both are meant",
                        noun = owner.noun(),
                        field = embedded.ident,
                        attr = owner.attr(),
                    ),
                ));
            }
            parent = Some(embedded);
        }
        Ok((parent, own))
    }

    /// Reads the supertype `field` embeds.
    fn parse(field: &'a Field, owner: Owner) -> syn::Result<Self> {
        let ident = field.ident.as_ref().ok_or_else(|| {
            syn::Error::new_spanned(
                field,
                format!(
                    "{} can only be derived for a struct with named fields",
                    owner.derive()
                ),
            )
        })?;
        for attr in &field.attrs {
            if !attr.path().is_ident(owner.attr()) {
                continue;
            }
            attr.parse_nested_meta(|meta| sub_alone(&meta, ident))?;
        }
        if !matches!(FieldShape::of(&field.ty)?, FieldShape::One(_)) {
            return Err(syn::Error::new_spanned(
                &field.ty,
                format!(
                    "`{ident}` holds the supertype's model whole: its type is the supertype's \
                     struct, not an `Option` or a set of it"
                ),
            ));
        }
        Ok(Self {
            ident,
            ty: &field.ty,
            owner,
        })
    }

    /// The supertype as the developer wrote it.
    pub(super) fn written(&self) -> String {
        let ty = self.ty;
        quote!(#ty).to_string().replace(' ', "")
    }

    /// The supertype's model type.
    pub(super) const fn ty(&self) -> &'a Type {
        self.ty
    }

    /// The supertype as its model trait: `<Parent as TypeqlEntity>`.
    pub(super) fn model(&self, core: &TokenStream) -> TokenStream {
        let ty = self.ty;
        let model = self.owner.model_trait(core);
        quote!(<#ty as #model>)
    }

    /// The `sub` of the subtype's type: the supertype's label.
    pub(super) fn sub(parent: Option<&Self>, core: &TokenStream) -> TokenStream {
        parent.map_or_else(
            || quote!(::core::option::Option::None),
            |parent| {
                let model = parent.model(core);
                quote!(::core::option::Option::Some(#model::TYPE.label))
            },
        )
    }

    /// The subtype's `ANCESTORS`: its supertype, then that type's own.
    pub(super) fn ancestors(&self, core: &TokenStream) -> TokenStream {
        let model = self.model(core);
        let kind = self.owner.type_struct(core);
        quote! {
            const ANCESTORS: &'static [#kind] = &#kind::lineage::<{ #model::ANCESTORS.len() + 1 }>(
                #model::TYPE,
                #model::ANCESTORS,
            );
        }
    }

    /// The subtype's `each_sealed_label`: the labels its supertype's ciphertexts are bound to,
    /// which its instances hold too, then its own.
    pub(super) fn each_sealed_label(&self, core: &TokenStream) -> TokenStream {
        let model = self.model(core);
        let own = self.owner.model_trait(core);
        quote! {
            fn each_sealed_label(visit: &mut dyn ::core::ops::FnMut(&'static str)) {
                #model::each_sealed_label(visit);
                if !<Self as #own>::SEALED.is_empty() {
                    visit(<Self as #own>::TYPE.label);
                    for label in <Self as #own>::SEALED {
                        visit(label);
                    }
                }
            }
        }
    }

    /// The check that an abstract `subtype` has an abstract supertype, reported at `at`, where
    /// `abstract` is written.
    pub(super) fn abstract_check(
        &self,
        core: &TokenStream,
        subtype: &Ident,
        at: proc_macro2::Span,
    ) -> TokenStream {
        let model = self.model(core);
        let parent = self.written();
        let attr = self.owner.attr();
        let message = format!(
            "`{subtype}` is abstract and its supertype `{parent}` is not: TypeDB has no abstract \
             subtype of a concrete type. Mark `{parent}` `#[{attr}(abstract)]` too, or remove \
             `abstract` from `{subtype}`"
        );
        quote::quote_spanned! {at=>
            ::core::assert!(#model::TYPE.is_abstract, #message);
        }
    }
}

/// Refuses whatever the attribute of the supertype's field `ident` says beside `sub`.
fn sub_alone(meta: &syn::meta::ParseNestedMeta<'_>, ident: &Ident) -> syn::Result<()> {
    if meta.path.is_ident("sub") {
        return Ok(());
    }
    Err(meta.error(format!(
        "`{ident}` holds the supertype's model and takes `sub` alone: what the supertype owns \
         is declared on its own fields"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    use syn::parse_quote;

    fn refusal(named: &FieldsNamed, owner: Owner) -> String {
        SuperField::split(named, owner)
            .err()
            .expect("refused")
            .to_string()
    }

    #[test]
    fn the_field_marked_sub_is_the_supertype_and_the_others_are_the_types_own() {
        let named: FieldsNamed = parse_quote!({
            #[entity(sub)]
            content: Content,
            body: String,
        });
        let (parent, own) = SuperField::split(&named, Owner::Entity).expect("read");
        let parent = parent.expect("a supertype");
        assert_eq!(parent.ident, "content");
        assert_eq!(parent.written(), "Content");
        assert_eq!(own.len(), 1);
    }

    #[test]
    fn a_struct_with_no_sub_field_has_no_supertype() {
        let named: FieldsNamed = parse_quote!({
            #[relation(sub)]
            content: Content,
        });
        let (parent, own) = SuperField::split(&named, Owner::Entity).expect("read");
        assert!(
            parent.is_none(),
            "`relation(sub)` says nothing to an entity"
        );
        assert_eq!(own.len(), 1);
    }

    #[test]
    fn a_second_supertype_is_refused() {
        let named: FieldsNamed = parse_quote!({
            #[relation(sub)]
            interaction: Interaction,
            #[relation(sub)]
            event: Event,
        });
        let refused = refusal(&named, Owner::Relation);
        assert!(
            refused.contains("a relation has one supertype"),
            "{refused}"
        );
        assert!(refused.contains("`event` is a second"), "{refused}");
    }

    #[test]
    fn a_supertype_field_takes_nothing_but_sub() {
        let named: FieldsNamed = parse_quote!({
            #[entity(sub, unique)]
            content: Content,
        });
        let refused = refusal(&named, Owner::Entity);
        assert!(refused.contains("takes `sub` alone"), "{refused}");
    }

    #[test]
    fn an_optional_supertype_is_refused() {
        let named: FieldsNamed = parse_quote!({
            #[entity(sub)]
            content: Option<Content>,
        });
        let refused = refusal(&named, Owner::Entity);
        assert!(refused.contains("model whole"), "{refused}");
    }
}
