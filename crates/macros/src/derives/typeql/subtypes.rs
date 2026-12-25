//! `#[derive(Subtypes)]`: an enum as the entity or relation types a read of their supertype is
//! decoded into.

use proc_macro::TokenStream;
use quote::{quote, quote_spanned};
use syn::spanned::Spanned as _;
use syn::{Data, DeriveInput, Fields, Ident, Path, Type, Variant, parse_macro_input};

use crate::derives::core_path;

pub(crate) fn derive(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand(&input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// One variant: its name, and the entity model it holds.
struct Listed<'a> {
    variant: &'a Ident,
    ty: &'a Type,
}

impl Listed<'_> {
    /// The entity's type as the developer wrote it.
    fn written(&self) -> String {
        let ty = self.ty;
        quote!(#ty).to_string().replace(' ', "")
    }
}

fn expand(input: &DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let name = &input.ident;
    let listed = variants(input)?;
    let of = supertype(input)?;

    let core = core_path();
    let typeql = quote!(#core::model::typeql);
    let model = quote!(#typeql::query::Queryable);
    let labels = listed.iter().map(|listed| {
        let ty = listed.ty;
        quote!(<#ty as #model>::LABEL)
    });
    let players = listed.iter().map(|listed| {
        let ty = listed.ty;
        quote!(<#ty as #model>::PLAYERS)
    });
    let decodes = listed.iter().map(|listed| {
        let (variant, ty) = (listed.variant, listed.ty);
        quote! {
            if label == <#ty as #model>::LABEL {
                return <#ty as #model>::from_parts(players, owned).map(Self::#variant);
            }
        }
    });
    let checks = listed.iter().map(|listed| checks(name, &of, listed, &core));

    Ok(quote! {
        impl #core::model::TypeqlSubtypes for #name {
            type Of = #of;

            const VARIANTS: &'static [&'static str] = &[#(#labels),*];

            const PLAYERS: &'static [&'static [#typeql::RolePlayer]] = &[#(#players),*];

            fn from_parts(
                label: &str,
                players: #typeql::RolePlayers,
                owned: #typeql::OwnedValues,
            ) -> ::core::result::Result<Self, #typeql::DecodeRefusal> {
                #(#decodes)*
                ::core::result::Result::Err(#typeql::DecodeRefusal::unlisted_type(
                    <#of as #model>::LABEL,
                    label,
                ))
            }
        }

        const _: () = {
            #(#checks)*
        };
    })
}

/// The compile-time checks of one variant of `name`: its model is `of` or a subtype of it, and
/// is not abstract, so an instance can be of exactly that type.
fn checks(
    name: &Ident,
    of: &Path,
    listed: &Listed<'_>,
    core: &proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let ty = listed.ty;
    let variant = listed.variant;
    let written = listed.written();
    let supertype = quote!(#of).to_string().replace(' ', "");
    let queryable = quote!(#core::model::typeql::query::Queryable);
    let model = quote!(<#ty as #queryable>);
    let no_subtype = format!(
        "`{written}` is no subtype of `{supertype}`: a variant of `{name}` holds `{supertype}` \
         or a model that embeds it, or a subtype of it, with `#[entity(sub)]` or \
         `#[relation(sub)]`. Remove the variant `{variant}`"
    );
    let no_instances = format!(
        "`{written}` is abstract, so no instance is of exactly that type: remove the variant \
         `{variant}` from `{name}`, and list the subtypes of `{written}` an instance can be"
    );
    quote_spanned! {ty.span()=>
        ::core::assert!(
            #core::model::typeql::query::descends_from(
                #model::LABEL,
                #model::SUPERTYPES,
                <#of as #queryable>::LABEL,
            ),
            #no_subtype
        );
        ::core::assert!(!#model::IS_ABSTRACT, #no_instances);
    }
}

/// The variants of the enum, each holding one entity model, and no entity twice.
fn variants(input: &DeriveInput) -> syn::Result<Vec<Listed<'_>>> {
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "Subtypes cannot be derived for a generic type; each variant holds one fixed entity",
        ));
    }
    let Data::Enum(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "Subtypes can only be derived for an enum whose variants each hold one entity \
             (e.g. `enum AnyContent { Post(Post), Page(Page) }`)",
        ));
    };
    if data.variants.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "list at least one subtype: a variant for each entity an instance can be \
             (e.g. `Post(Post)`)",
        ));
    }
    let mut listed: Vec<Listed<'_>> = Vec::new();
    for variant in &data.variants {
        let next = Listed {
            variant: &variant.ident,
            ty: held(variant)?,
        };
        if let Some(earlier) = listed
            .iter()
            .find(|earlier| earlier.written() == next.written())
        {
            return Err(syn::Error::new_spanned(
                next.ty,
                format!(
                    "`{}` is listed twice, by `{}` and by `{}`: an instance is one variant, \
                     remove one",
                    next.written(),
                    earlier.variant,
                    next.variant
                ),
            ));
        }
        listed.push(next);
    }
    Ok(listed)
}

/// The one entity model `variant` holds.
fn held(variant: &Variant) -> syn::Result<&Type> {
    if let Fields::Unnamed(fields) = &variant.fields {
        let mut fields = fields.unnamed.iter();
        if let (Some(field), None) = (fields.next(), fields.next()) {
            return Ok(&field.ty);
        }
    }
    Err(syn::Error::new_spanned(
        variant,
        format!(
            "a variant holds the model of one entity: write `{name}(Entity)`, where `Entity` \
             is the `#[derive(Entity)]` struct an instance of that type is read into",
            name = variant.ident
        ),
    ))
}

/// The supertype `#[subtypes(of = Supertype)]` names.
fn supertype(input: &DeriveInput) -> syn::Result<Path> {
    let mut of = None;
    for attr in &input.attrs {
        if !attr.path().is_ident("subtypes") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("of") {
                of = Some(meta.value()?.parse()?);
                Ok(())
            } else {
                Err(meta.error("unknown `#[subtypes(...)]` attribute; valid: of = Supertype"))
            }
        })?;
    }
    of.ok_or_else(|| {
        syn::Error::new_spanned(
            &input.ident,
            "name the supertype the variants are subtypes of: `#[subtypes(of = Supertype)]`, \
             where `Supertype` is the `#[derive(Entity)]` struct a query reads",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use syn::parse_quote;

    fn refusal(input: &DeriveInput) -> String {
        expand(input).expect_err("refused").to_string()
    }

    #[test]
    fn an_enum_of_entities_under_a_supertype_is_taken() {
        let input: DeriveInput = parse_quote!(
            #[subtypes(of = Content)]
            enum AnyContent {
                Post(Post),
                Page(crate::pages::Page),
            }
        );
        let listed = variants(&input).expect("read");
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[1].written(), "crate::pages::Page");
        assert!(expand(&input).is_ok());
    }

    #[test]
    fn a_struct_is_refused_with_the_shape_to_write() {
        let input: DeriveInput = parse_quote!(
            #[subtypes(of = Content)]
            struct AnyContent(Post);
        );
        assert!(refusal(&input).contains("only be derived for an enum"));
    }

    #[test]
    fn an_enum_with_no_supertype_is_refused_with_the_attribute_to_write() {
        let input: DeriveInput = parse_quote!(
            enum AnyContent {
                Post(Post),
            }
        );
        assert!(refusal(&input).contains("#[subtypes(of = Supertype)]"));
    }

    #[test]
    fn a_variant_that_holds_no_single_entity_is_refused() {
        let unit: DeriveInput = parse_quote!(
            #[subtypes(of = Content)]
            enum AnyContent {
                Post,
            }
        );
        assert!(refusal(&unit).contains("write `Post(Entity)`"));
        let two: DeriveInput = parse_quote!(
            #[subtypes(of = Content)]
            enum AnyContent {
                Post(Post, Page),
            }
        );
        assert!(refusal(&two).contains("a variant holds the model of one entity"));
    }

    #[test]
    fn an_entity_listed_twice_is_refused() {
        let input: DeriveInput = parse_quote!(
            #[subtypes(of = Content)]
            enum AnyContent {
                Post(Post),
                Again(Post),
            }
        );
        let refused = refusal(&input);
        assert!(refused.contains("`Post` is listed twice"), "{refused}");
    }

    #[test]
    fn an_enum_with_no_variant_is_refused() {
        let input: DeriveInput = parse_quote!(
            #[subtypes(of = Content)]
            enum AnyContent {}
        );
        assert!(refusal(&input).contains("list at least one subtype"));
    }
}
