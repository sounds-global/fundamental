//! [`imported_as`]: the paths a source file's top-level `use` items import under one name.

use syn::{Ident, Item, UseTree, parse_file};

/// The paths the top-level `use` items of `source` import under `name`, such as
/// `["domain_acme::CreateInvoice"]` for `CreateInvoice` in a file that has
/// `use domain_acme::{CreateInvoice, SendInvoice};`.
///
/// A renamed import counts under the name after `as`; a glob imports nothing by name.
///
/// # Errors
/// The [`syn::Error`] that says where and why `source` does not parse as Rust.
pub(crate) fn imported_as(source: &str, name: &str) -> Result<Vec<String>, syn::Error> {
    let file = parse_file(source)?;
    let mut bound = Vec::new();
    for item in &file.items {
        if let Item::Use(used) = item {
            bind(&used.tree, &mut Vec::new(), &mut bound);
        }
    }
    Ok(bound
        .into_iter()
        .filter(|(bare, _)| bare == name)
        .map(|(_, path)| path)
        .collect())
}

/// Pushes onto `out` each name `tree` binds, under the path segments `prefix`, with the path it
/// names.
fn bind(tree: &UseTree, prefix: &mut Vec<String>, out: &mut Vec<(String, String)>) {
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            bind(&path.tree, prefix, out);
            prefix.pop();
        }
        UseTree::Name(leaf) if leaf.ident == "self" => {
            if let Some(last) = prefix.last() {
                out.push((last.clone(), prefix.join("::")));
            }
        }
        UseTree::Name(leaf) => out.push((leaf.ident.to_string(), joined(prefix, &leaf.ident))),
        UseTree::Rename(renamed) => {
            out.push((renamed.rename.to_string(), joined(prefix, &renamed.ident)));
        }
        UseTree::Group(group) => {
            for branch in &group.items {
                bind(branch, prefix, out);
            }
        }
        UseTree::Glob(_) => {}
    }
}

/// `prefix` followed by `last`, joined by `::`.
fn joined(prefix: &[String], last: &Ident) -> String {
    prefix
        .iter()
        .map(String::as_str)
        .chain([last.to_string().as_str()])
        .collect::<Vec<_>>()
        .join("::")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(source: &str, name: &str) -> Vec<String> {
        imported_as(source, name).expect("valid Rust")
    }

    #[test]
    fn a_plain_import_binds_its_last_segment() {
        assert_eq!(
            paths("use domain_acme::CreateInvoice;\n", "CreateInvoice"),
            ["domain_acme::CreateInvoice"]
        );
    }

    #[test]
    fn a_grouped_import_binds_each_of_its_names() {
        let source = "use domain_acme::{CreateInvoice, actions::{SendInvoice}};\n";
        assert_eq!(
            paths(source, "SendInvoice"),
            ["domain_acme::actions::SendInvoice"]
        );
    }

    #[test]
    fn a_renamed_import_binds_the_name_after_as() {
        let source = "use domain_billing::CreateThing as BillThing;\n";
        assert_eq!(paths(source, "BillThing"), ["domain_billing::CreateThing"]);
        assert!(paths(source, "CreateThing").is_empty());
    }

    #[test]
    fn a_self_import_binds_its_module() {
        assert_eq!(
            paths("use domain_acme::{self};\n", "domain_acme"),
            ["domain_acme"]
        );
    }

    #[test]
    fn a_glob_binds_nothing() {
        assert!(paths("use domain_acme::*;\n", "CreateInvoice").is_empty());
    }

    #[test]
    fn an_import_inside_a_module_binds_nothing() {
        let source = "mod tests {\n    use domain_acme::CreateInvoice;\n}\n";
        assert!(paths(source, "CreateInvoice").is_empty());
    }

    #[test]
    fn every_import_of_the_name_is_returned() {
        let source = "use a::Thing;\nuse b::Thing;\n";
        assert_eq!(paths(source, "Thing"), ["a::Thing", "b::Thing"]);
    }

    #[test]
    fn a_source_that_is_not_rust_is_the_error_saying_where() {
        let error = imported_as("use a::b;\nuse c::;\n", "a").unwrap_err();
        let at = error.span().start();
        assert_eq!((at.line, at.column), (2, 7), "{error}");
    }
}
