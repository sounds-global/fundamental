//! [`glob_of`]: the module a public `use` item re-exports whole.

use syn::{Item, UseTree, Visibility};

/// The module `item` re-exports whole when it is a public glob `use` of one module:
/// `document` for `pub use document::*;`, however it is spaced or commented. A named re-export
/// (`pub use document::Document;`), a glob that is not `pub`, a nested path
/// (`pub use self::document::*;`) and any other item re-export no module.
pub(crate) fn glob_of(item: &Item) -> Option<String> {
    let Item::Use(used) = item else {
        return None;
    };
    if !matches!(used.vis, Visibility::Public(_)) {
        return None;
    }
    match &used.tree {
        UseTree::Path(path) if matches!(*path.tree, UseTree::Glob(_)) => {
            Some(path.ident.to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use syn::parse_str;

    use super::*;

    fn glob(source: &str) -> Option<String> {
        glob_of(&parse_str::<Item>(source).unwrap())
    }

    #[test]
    fn a_public_glob_re_exports_its_module() {
        assert_eq!(glob("pub use document::*;").as_deref(), Some("document"));
    }

    #[test]
    fn a_public_glob_spaced_otherwise_re_exports_its_module() {
        assert_eq!(glob("pub use document :: * ;").as_deref(), Some("document"));
    }

    #[test]
    fn a_named_re_export_re_exports_no_module() {
        assert_eq!(glob("pub use document::Document;"), None);
    }

    #[test]
    fn a_glob_that_is_not_pub_re_exports_no_module() {
        assert_eq!(glob("use document::*;"), None);
    }

    #[test]
    fn a_crate_visible_glob_re_exports_no_module() {
        assert_eq!(glob("pub(crate) use document::*;"), None);
    }

    #[test]
    fn a_nested_glob_re_exports_no_module() {
        assert_eq!(glob("pub use self::document::*;"), None);
    }

    #[test]
    fn an_item_that_is_not_a_use_re_exports_no_module() {
        assert_eq!(glob("pub mod document;"), None);
    }
}
