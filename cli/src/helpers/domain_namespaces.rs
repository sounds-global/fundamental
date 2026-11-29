//! [`domain_namespaces`]: the authorization namespaces a domain crate's `authz` module declares.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use syn::punctuated::Punctuated;
use syn::{Attribute, Item, ItemEnum, Token, UseTree, Visibility};
use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::{DomainCrate, DomainModule};

/// The namespaces `domain`, under the workspace `root`, declares in its `authz` module, each by
/// its path as an app names it (`domain_acme::authz::Document`), sorted by that path.
///
/// A namespace is a `pub enum` that derives `Namespace`, declared in `src/authz/mod.rs` or in a
/// child module that `mod.rs` re-exports whole (`pub use document::*;`), as
/// `fun generate namespace` writes one. A domain with no `authz` module declares none. A file
/// that does not parse, or a re-exported child module whose file does not exist, is skipped
/// with a warning, so the app lists what can be read and the developer adds the rest.
///
/// # Errors
/// [`CliError::Io`] when a file of the module exists and cannot be read.
#[instrument(skip(root), fields(package = domain.package()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn domain_namespaces(
    root: &Path,
    domain: &DomainCrate,
) -> Result<Vec<String>, CliError> {
    let module_dir = domain
        .dir_under(root)
        .join("src")
        .join(DomainModule::Authz.name());
    let Some(module) = read_parsed(&module_dir.join("mod.rs"))? else {
        debug!("the domain has no authz module; it declares no namespace");
        return Ok(Vec::new());
    };
    let mut names = namespaces_in(&module);
    for child in re_exported_modules(&module) {
        match read_parsed(&module_dir.join(format!("{child}.rs")))? {
            Some(file) => names.extend(namespaces_in(&file)),
            None => warn!(
                module = child,
                "the authz module re-exports a child module with no file of its own; skipped"
            ),
        }
    }
    let prefix = format!("{}::{}", domain.crate_name(), DomainModule::Authz.name());
    let mut paths: Vec<String> = names
        .into_iter()
        .map(|name| format!("{prefix}::{name}"))
        .collect();
    paths.sort();
    paths.dedup();
    debug!(count = paths.len(), "read the domain's namespaces");
    Ok(paths)
}

/// The file at `path`, parsed: `None` when it does not exist, or does not parse (which is a
/// warning naming the file and why).
///
/// # Errors
/// [`CliError::Io`] when it exists and cannot be read.
fn read_parsed(path: &Path) -> Result<Option<syn::File>, CliError> {
    let Some(source) = read_source(path)? else {
        return Ok(None);
    };
    match syn::parse_file(&source) {
        Ok(file) => Ok(Some(file)),
        Err(error) => {
            warn!(
                path = %path.display(),
                %error,
                "a file of the authz module does not parse; its namespaces are not read"
            );
            Ok(None)
        }
    }
}

/// The text of the file at `path`: `None` when it does not exist, which is logged.
///
/// # Errors
/// [`CliError::Io`] when it exists and cannot be read.
fn read_source(path: &Path) -> Result<Option<String>, CliError> {
    match fs::read_to_string(path) {
        Ok(source) => Ok(Some(source)),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            debug!(path = %path.display(), "no such file");
            Ok(None)
        }
        Err(e) => Err(CliError::Io {
            path: path.display().to_string(),
            reason: e.to_string(),
        }),
    }
}

/// The names of the `pub enum`s deriving `Namespace` at the top level of `file`.
fn namespaces_in(file: &syn::File) -> Vec<String> {
    file.items
        .iter()
        .filter_map(|item| match item {
            Item::Enum(declared) if is_public_namespace(declared) => {
                Some(declared.ident.to_string())
            }
            _ => None,
        })
        .collect()
}

/// Whether `declared` is `pub` and derives `Namespace`, by that name or a path ending in it.
fn is_public_namespace(declared: &ItemEnum) -> bool {
    matches!(declared.vis, Visibility::Public(_)) && declared.attrs.iter().any(derives_namespace)
}

/// Whether `attr` is a `#[derive(...)]` that lists `Namespace`.
fn derives_namespace(attr: &Attribute) -> bool {
    if !attr.path().is_ident("derive") {
        return false;
    }
    attr.parse_args_with(Punctuated::<syn::Path, Token![,]>::parse_terminated)
        .map(|paths| {
            paths
                .iter()
                .any(|path| path.segments.last().is_some_and(|s| s.ident == "Namespace"))
        })
        .unwrap_or_else(|error| {
            debug!(%error, "a derive list that does not parse names no namespace");
            false
        })
}

/// The child modules `file` declares and re-exports whole: each `mod <name>;` with a
/// `pub use <name>::*;`.
fn re_exported_modules(file: &syn::File) -> Vec<String> {
    let declared: Vec<String> = file
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Mod(module) if module.content.is_none() => Some(module.ident.to_string()),
            _ => None,
        })
        .collect();
    let globbed: Vec<String> = file
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Use(used) if matches!(used.vis, Visibility::Public(_)) => glob_of(&used.tree),
            _ => None,
        })
        .collect();
    declared
        .into_iter()
        .filter(|name| globbed.contains(name))
        .collect()
}

/// The module `tree` re-exports whole: `document` for `document::*`.
fn glob_of(tree: &UseTree) -> Option<String> {
    match tree {
        UseTree::Path(path) if matches!(*path.tree, UseTree::Glob(_)) => {
            Some(path.ident.to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::{ShopProject, logged};

    const DOCUMENT: &str = "use fundamental::Namespace;\n\n\
        #[derive(Namespace)]\npub enum Document {}\n";

    fn shop() -> DomainCrate {
        DomainCrate::scaffolded_as("shop")
    }

    fn namespaces(project: &ShopProject) -> Vec<String> {
        domain_namespaces(project.project().root(), &shop()).unwrap()
    }

    #[test]
    fn a_domain_without_an_authz_module_declares_none() {
        let project = ShopProject::new();
        assert!(namespaces(&project).is_empty());
    }

    #[test]
    fn a_re_exported_child_module_s_namespace_is_named_by_its_path_in_authz() {
        let project = ShopProject::new();
        project.put(
            "domain/shop/src/authz/mod.rs",
            "mod document;\npub use document::*;\n",
        );
        project.put("domain/shop/src/authz/document.rs", DOCUMENT);
        assert_eq!(namespaces(&project), ["domain_shop::authz::Document"]);
    }

    #[test]
    fn a_namespace_declared_in_the_module_itself_is_named() {
        let project = ShopProject::new();
        project.put(
            "domain/shop/src/authz/mod.rs",
            "#[derive(fundamental::Namespace)]\npub enum User {}\n",
        );
        assert_eq!(namespaces(&project), ["domain_shop::authz::User"]);
    }

    #[test]
    fn the_namespaces_are_sorted_by_path() {
        let project = ShopProject::new();
        project.put(
            "domain/shop/src/authz/mod.rs",
            "mod user;\npub use user::*;\nmod document;\npub use document::*;\n",
        );
        project.put(
            "domain/shop/src/authz/user.rs",
            "#[derive(Namespace)]\npub enum User {}\n",
        );
        project.put("domain/shop/src/authz/document.rs", DOCUMENT);
        assert_eq!(
            namespaces(&project),
            ["domain_shop::authz::Document", "domain_shop::authz::User"]
        );
    }

    #[test]
    fn a_private_enum_an_enum_without_the_derive_and_a_struct_are_not_namespaces() {
        let project = ShopProject::new();
        project.put(
            "domain/shop/src/authz/mod.rs",
            "#[derive(Namespace)]\nenum Hidden {}\n\
             #[derive(Debug)]\npub enum Plain {}\n\
             #[derive(Namespace)]\npub struct Shape;\n",
        );
        assert!(namespaces(&project).is_empty());
    }

    #[test]
    fn a_child_module_that_is_not_re_exported_is_not_read() {
        let project = ShopProject::new();
        project.put("domain/shop/src/authz/mod.rs", "mod document;\n");
        project.put("domain/shop/src/authz/document.rs", DOCUMENT);
        assert!(namespaces(&project).is_empty());
    }

    #[test]
    fn a_file_that_does_not_parse_is_skipped_with_a_warning_naming_it() {
        let project = ShopProject::new();
        project.put(
            "domain/shop/src/authz/mod.rs",
            "mod document;\npub use document::*;\n",
        );
        project.put("domain/shop/src/authz/document.rs", "pub enum {");
        let (found, logs) = logged(|| domain_namespaces(project.project().root(), &shop()));
        assert!(found.unwrap().is_empty());
        assert!(
            logs.contains("WARN")
                && logs.contains("a file of the authz module does not parse")
                && logs.contains("document.rs"),
            "{logs}"
        );
    }

    #[test]
    fn a_re_exported_module_with_no_file_is_skipped_with_a_warning() {
        let project = ShopProject::new();
        project.put(
            "domain/shop/src/authz/mod.rs",
            "mod document;\npub use document::*;\n",
        );
        let (found, logs) = logged(|| domain_namespaces(project.project().root(), &shop()));
        assert!(found.unwrap().is_empty());
        assert!(
            logs.contains("WARN") && logs.contains("module=\"document\""),
            "{logs}"
        );
    }

    #[test]
    fn a_module_file_that_cannot_be_read_is_an_io_error() {
        let project = ShopProject::new();
        project.put("domain/shop/src/authz/mod.rs/inside", "");
        let error = domain_namespaces(project.project().root(), &shop()).unwrap_err();
        assert!(
            matches!(&error, CliError::Io { path, .. } if path.ends_with("mod.rs")),
            "{error:?}"
        );
    }
}
