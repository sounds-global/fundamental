//! The one recogniser of an `Option<T>` field type, shared by every derive.

use syn::{GenericArgument, PathArguments, Type};

/// The module paths an `Option` is recognised under; any other path names some other type.
const OPTION_MODULES: [&[&str]; 4] = [&[], &["option"], &["std", "option"], &["core", "option"]];

/// The `T` of a type that is syntactically `Option<T>`: bare, or under `option::`,
/// `std::option::` or `core::option::`.
pub(crate) fn option_inner(ty: &Type) -> Option<&Type> {
    let Type::Path(type_path) = ty else {
        return None;
    };
    if type_path.qself.is_some() {
        return None;
    }
    let segments = &type_path.path.segments;
    let last = segments.last()?;
    if last.ident != "Option" {
        return None;
    }
    let module = || {
        segments
            .iter()
            .take(segments.len() - 1)
            .map(|segment| &segment.ident)
    };
    if !OPTION_MODULES.iter().any(|path| module().eq(path.iter())) {
        return None;
    }
    let PathArguments::AngleBracketed(args) = &last.arguments else {
        return None;
    };
    match args.args.first()? {
        GenericArgument::Type(inner) => Some(inner),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use quote::quote;
    use syn::parse_quote;

    fn inner_of(ty: &Type) -> Option<String> {
        option_inner(ty).map(|inner| quote!(#inner).to_string())
    }

    #[test]
    fn a_bare_option_gives_its_inner_type() {
        assert_eq!(inner_of(&parse_quote!(Option<u32>)).as_deref(), Some("u32"));
    }

    #[test]
    fn an_option_under_the_option_module_gives_its_inner_type() {
        assert_eq!(
            inner_of(&parse_quote!(option::Option<String>)).as_deref(),
            Some("String")
        );
    }

    #[test]
    fn an_option_under_std_gives_its_inner_type() {
        assert_eq!(
            inner_of(&parse_quote!(std::option::Option<Vec<u8>>)).as_deref(),
            Some("Vec < u8 >")
        );
    }

    #[test]
    fn an_option_under_core_with_a_leading_colon_gives_its_inner_type() {
        assert_eq!(
            inner_of(&parse_quote!(::core::option::Option<i64>)).as_deref(),
            Some("i64")
        );
    }

    #[test]
    fn an_option_under_another_path_is_not_an_option() {
        assert_eq!(inner_of(&parse_quote!(my::Option<u32>)), None);
    }

    #[test]
    fn a_bare_option_without_arguments_is_not_an_option() {
        assert_eq!(inner_of(&parse_quote!(Option)), None);
    }

    #[test]
    fn a_vec_is_not_an_option() {
        assert_eq!(inner_of(&parse_quote!(Vec<u32>)), None);
    }

    #[test]
    fn a_non_path_type_is_not_an_option() {
        assert_eq!(inner_of(&parse_quote!(&'static str)), None);
        assert_eq!(inner_of(&parse_quote!((u32, u32))), None);
    }

    #[test]
    fn a_qualified_self_option_is_not_an_option() {
        assert_eq!(inner_of(&parse_quote!(<T as Trait>::Option<u32>)), None);
    }
}
