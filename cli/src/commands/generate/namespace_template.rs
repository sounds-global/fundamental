//! Rendering of a generated namespace source file.

use super::ItemName;

/// The domain crate's `src/authz/<snake>.rs` source for `name`: the `<Pascal>` authorization
/// object type, whose namespace is `<snake>`.
///
/// The type is `pub` so an app's assembled schema and its checks can name it; it starts with no
/// relation, with how one is written spelled out.
pub(super) fn namespace_template(name: &ItemName) -> String {
    let (snake, pascal) = (name.snake(), name.pascal());
    format!(
        "//! The `{pascal}` authorization namespace: the relations a subject can hold on a {snake}.\n\n\
         use fundamental::Namespace;\n\n\
         /// The `{snake}` namespace: an object type permissions are checked on.\n\
         #[derive(Namespace)]\n\
         pub enum {pascal} {{\n\
         \x20   // Its relations, each a variant with its rule, such as\n\
         \x20   // `#[relation(direct(User))] Owner,` or `#[relation(union(Owner, direct(User)))] Viewer,`\n\
         \x20   // with the namespaces they name brought into scope (`use super::User;`).\n\
         }}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document() -> String {
        namespace_template(&ItemName::parse("document").unwrap())
    }

    #[test]
    fn the_namespace_is_a_public_type_named_in_pascal_case() {
        let src = document();
        assert!(
            src.contains("#[derive(Namespace)]\npub enum Document {"),
            "{src}"
        );
    }

    #[test]
    fn the_namespace_is_named_after_its_snake_case_name() {
        let src = namespace_template(&ItemName::parse("shared_folder").unwrap());
        assert!(src.contains("pub enum SharedFolder {"), "{src}");
        assert!(src.contains("The `shared_folder` namespace"), "{src}");
    }

    #[test]
    fn the_generated_source_parses() {
        syn::parse_file(&document()).expect("generated namespace source must parse");
    }

    #[test]
    fn the_file_holds_no_gate_of_its_own() {
        assert!(!document().contains("cfg"));
    }
}
