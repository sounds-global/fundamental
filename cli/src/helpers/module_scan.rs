//! [`ModuleScan`]: a [`ModuleSource`] parsed once, which decides whether it declares or
//! re-exports a module.

use syn::{File, Item};

use crate::helpers::{ModuleCheck, ModuleSource, glob_of};

/// A [`ModuleSource`] parsed once, from [`ModuleSource::scan`]. A source that parsed is checked
/// item by item; one that did not counts only whole lines, as [`ModuleSource::has_line`]
/// decides. Every answer applies that rule, so no caller chooses its own fallback.
#[derive(Debug)]
pub(crate) struct ModuleScan<'s> {
    /// The source the scan read, which answers the whole-line fallback.
    source: &'s ModuleSource<'s>,
    /// The source parsed, or `None` when it does not parse.
    file: Option<File>,
}

impl<'s> ModuleScan<'s> {
    /// The scan of `source`, whose parse is `file`.
    pub(crate) const fn new(source: &'s ModuleSource<'s>, file: Option<File>) -> Self {
        Self { source, file }
    }

    /// Which check the scan's answers use: the item scan when the source parsed, the whole line
    /// otherwise.
    pub(crate) const fn check(&self) -> ModuleCheck {
        match self.file {
            Some(_) => ModuleCheck::ItemScan,
            None => ModuleCheck::WholeLine,
        }
    }

    /// Whether the source declares the module `name`: by any top-level `mod <name>`, whatever
    /// its visibility, attributes or `cfg` gate, inline or not, when it parsed; by the whole
    /// line `fallback_line` when it did not.
    pub(crate) fn declares_module(&self, name: &str, fallback_line: &str) -> bool {
        self.file.as_ref().map_or_else(
            || self.source.has_line(fallback_line),
            |file| {
                file.items
                    .iter()
                    .any(|item| matches!(item, Item::Mod(module) if module.ident == name))
            },
        )
    }

    /// Whether the source re-exports the module `name` whole: by any top-level public glob `use`
    /// of it, as [`glob_of()`] decides, when it parsed; by the whole line `fallback_line` when
    /// it did not.
    pub(crate) fn re_exports(&self, name: &str, fallback_line: &str) -> bool {
        self.file.as_ref().map_or_else(
            || self.source.has_line(fallback_line),
            |file| {
                file.items
                    .iter()
                    .any(|item| glob_of(item).is_some_and(|globbed| globbed == name))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    /// A module file with an unclosed brace, which `syn` cannot parse.
    const UNPARSED: &str = "mod hello;\npub use hello::*;\nfn broken() {\n";

    /// Asks `ask` of the scan of a module file holding `text`.
    fn scanned<T>(text: &str, ask: impl FnOnce(&ModuleScan<'_>) -> T) -> T {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("mod.rs");
        fs::write(&path, text).unwrap();
        let source = ModuleSource::read(&path).unwrap();
        let scan = source.scan();
        ask(&scan)
    }

    #[test]
    fn a_source_that_parses_is_checked_by_the_item_scan() {
        assert_eq!(
            scanned("mod hello;\n", |scan| scan.check()),
            ModuleCheck::ItemScan
        );
    }

    #[test]
    fn a_source_that_does_not_parse_is_checked_by_the_whole_line() {
        assert_eq!(
            scanned(UNPARSED, |scan| scan.check()),
            ModuleCheck::WholeLine
        );
    }

    #[test]
    fn a_module_in_another_form_is_declared() {
        let text = "#[cfg(test)]\npub(crate) mod hello;\n";
        assert!(scanned(text, |scan| scan.declares_module("hello", "mod hello;")));
    }

    #[test]
    fn a_module_of_another_name_is_not_declared() {
        assert!(!scanned("mod hellos;\n", |scan| scan
            .declares_module("hello", "mod hello;")));
    }

    #[test]
    fn a_nested_module_is_not_declared_at_the_top_level() {
        let text = "mod inner {\n    mod hello;\n}\n";
        assert!(!scanned(text, |scan| scan.declares_module("hello", "mod hello;")));
    }

    #[test]
    fn an_unparsed_source_declares_the_module_by_its_whole_line() {
        assert!(scanned(UNPARSED, |scan| scan.declares_module("hello", "mod hello;")));
    }

    #[test]
    fn an_unparsed_source_without_the_whole_line_does_not_declare_the_module() {
        assert!(!scanned(UNPARSED, |scan| scan
            .declares_module("hello", "pub mod hello;")));
    }

    #[test]
    fn a_public_glob_spaced_otherwise_is_the_re_export() {
        let text = "mod hello;\npub use hello :: *; // greeting\n";
        assert!(scanned(text, |scan| scan.re_exports("hello", "pub use hello::*;")));
    }

    #[test]
    fn a_named_re_export_is_not_the_glob() {
        let text = "mod hello;\npub use hello::Hello;\n";
        assert!(!scanned(text, |scan| scan.re_exports("hello", "pub use hello::*;")));
    }

    #[test]
    fn a_glob_of_another_module_is_not_the_re_export() {
        let text = "pub use hellos::*;\n";
        assert!(!scanned(text, |scan| scan.re_exports("hello", "pub use hello::*;")));
    }

    #[test]
    fn an_unparsed_source_re_exports_by_its_whole_line() {
        assert!(scanned(UNPARSED, |scan| scan
            .re_exports("hello", "pub use hello::*;")));
    }

    #[test]
    fn an_unparsed_source_spaced_otherwise_does_not_re_export() {
        let text = "pub use hello :: *;\nfn broken() {\n";
        assert!(!scanned(text, |scan| scan.re_exports("hello", "pub use hello::*;")));
    }
}
