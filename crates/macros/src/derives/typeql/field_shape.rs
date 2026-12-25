//! How many values a model field holds, read from its type.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{GenericArgument, PathArguments, Type};

use crate::derives::option_inner::option_inner;

/// A field's type as TypeDB stores it: how many values, and of what type.
pub(super) enum FieldShape<'a> {
    /// `T`: exactly one.
    One(&'a Type),
    /// `Option<T>`: none or one.
    Optional(&'a Type),
    /// `BTreeSet<T>`: any number, with no order and no duplicates.
    Set(&'a Type),
}

impl<'a> FieldShape<'a> {
    /// Reads the shape of `ty`.
    ///
    /// A `Vec` or a `HashSet` is refused: TypeDB has no lists, and a model's set is a
    /// `BTreeSet`, whose order makes two models comparable.
    pub(super) fn of(ty: &'a Type) -> syn::Result<Self> {
        if let Some(inner) = option_inner(ty) {
            return Ok(Self::Optional(inner));
        }
        match collection(ty) {
            Some(("BTreeSet", inner)) => Ok(Self::Set(inner)),
            Some(("Vec", _)) => Err(syn::Error::new_spanned(
                ty,
                "TypeDB has no lists: an owner holds a set of values, with no order and no \
                 duplicates. Use `BTreeSet<T>`",
            )),
            Some((_, _)) => Err(syn::Error::new_spanned(
                ty,
                "a set of values is a `BTreeSet<T>`, whose order makes two models comparable",
            )),
            None => Ok(Self::One(ty)),
        }
    }

    /// The type of one value.
    pub(super) fn value(&self) -> &'a Type {
        match self {
            Self::One(ty) | Self::Optional(ty) | Self::Set(ty) => ty,
        }
    }

    /// The `Cardinality` constant this shape is stored with.
    pub(super) fn cardinality(&self, core: &TokenStream) -> TokenStream {
        match self {
            Self::One(_) => quote!(#core::model::typeql::Cardinality::ONE),
            Self::Optional(_) => quote!(#core::model::typeql::Cardinality::OPTIONAL),
            Self::Set(_) => quote!(#core::model::typeql::Cardinality::MANY),
        }
    }
}

/// The name and the one type argument of a `Vec`, `BTreeSet` or `HashSet`, by its last segment.
fn collection(ty: &Type) -> Option<(&'static str, &Type)> {
    let Type::Path(type_path) = ty else {
        return None;
    };
    let last = type_path.path.segments.last()?;
    let name = ["BTreeSet", "Vec", "HashSet"]
        .into_iter()
        .find(|name| last.ident == name)?;
    let PathArguments::AngleBracketed(args) = &last.arguments else {
        return None;
    };
    match args.args.first()? {
        GenericArgument::Type(inner) => Some((name, inner)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use syn::parse_quote;

    fn shape(ty: &Type) -> &'static str {
        match FieldShape::of(ty) {
            Ok(FieldShape::One(_)) => "one",
            Ok(FieldShape::Optional(_)) => "optional",
            Ok(FieldShape::Set(_)) => "set",
            Err(_) => "refused",
        }
    }

    #[test]
    fn a_bare_type_holds_one_value() {
        assert_eq!(shape(&parse_quote!(String)), "one");
    }

    #[test]
    fn an_option_holds_none_or_one() {
        assert_eq!(shape(&parse_quote!(Option<i64>)), "optional");
    }

    #[test]
    fn a_btree_set_holds_any_number() {
        assert_eq!(shape(&parse_quote!(BTreeSet<String>)), "set");
        assert_eq!(
            shape(&parse_quote!(std::collections::BTreeSet<String>)),
            "set"
        );
    }

    #[test]
    fn a_vec_is_refused_for_typedb_has_no_lists() {
        let ty: Type = parse_quote!(Vec<String>);
        let refused = FieldShape::of(&ty).err().expect("refused").to_string();
        assert!(refused.contains("TypeDB has no lists"), "{refused}");
        assert!(refused.contains("BTreeSet<T>"), "{refused}");
    }

    #[test]
    fn a_hash_set_is_refused_for_a_btree_set() {
        assert_eq!(shape(&parse_quote!(HashSet<String>)), "refused");
    }
}
