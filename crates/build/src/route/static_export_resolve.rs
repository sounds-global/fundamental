//! Detect what a page file says about a static export: only the names are read.

use syn::{File, Item};

use super::loader_resolve::{is_public, use_tree_binds};

const STATIC_EXPORT: &str = "STATIC_EXPORT";

/// Whether the page file exports a public `STATIC_EXPORT` constant, directly or by a `pub use`
/// re-export: whether a static export writes the page.
pub(crate) fn declares_static_export(parsed: &File) -> bool {
    parsed.items.iter().any(|item| match item {
        Item::Const(constant) => is_public(&constant.vis) && constant.ident == STATIC_EXPORT,
        Item::Use(item) => is_public(&item.vis) && use_tree_binds(&item.tree, STATIC_EXPORT),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::declares_static_export;
    use syn::File;

    fn parse(src: &str) -> File {
        syn::parse_file(src).expect("valid source")
    }

    #[test]
    fn a_page_that_says_nothing_is_generated_as_it_always_was() {
        assert!(!declares_static_export(&parse("pub fn page() {}")));
    }

    #[test]
    fn a_public_constant_is_the_declaration_whatever_its_value() {
        assert!(declares_static_export(&parse(
            "pub const STATIC_EXPORT: bool = false;\npub fn page() {}"
        )));
        assert!(declares_static_export(&parse(
            "pub const STATIC_EXPORT: bool = cfg!(feature = \"docs\");"
        )));
    }

    #[test]
    fn a_re_export_declares_it_including_under_a_rename() {
        assert!(declares_static_export(&parse(
            "pub use crate::export::STATIC_EXPORT;"
        )));
        assert!(declares_static_export(&parse(
            "pub use crate::export::OFF as STATIC_EXPORT;"
        )));
    }

    #[test]
    fn a_private_constant_or_a_glob_is_not_a_declaration() {
        assert!(!declares_static_export(&parse(
            "const STATIC_EXPORT: bool = false;"
        )));
        assert!(!declares_static_export(&parse(
            "pub(crate) const STATIC_EXPORT: bool = false;"
        )));
        assert!(!declares_static_export(&parse("pub use crate::export::*;")));
    }
}
