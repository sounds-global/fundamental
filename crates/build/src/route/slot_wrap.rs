//! The slots generated page views are wrapped in: one per layout, one for the page.

use std::collections::BTreeMap;
use std::path::Path;

use super::route::Route;
use super::route_tree::RouteTree;

/// `inner` handed to the layout `file` as its children, inside the layout's slot.
///
/// The slot takes the layout's module name as its identity, never its file path, and the
/// layout's URL prefix as its depth. `frame`, the name of a bound frame, goes ahead of the
/// children. A layout the scan or the includes lost fails the build with a `compile_error!`
/// naming the file, as a policy the includes lost does, rather than being given a guessed depth.
pub(super) fn layout_call(
    tree: &RouteTree,
    layout_idents: &BTreeMap<&Path, String>,
    file: &Path,
    frame: Option<&str>,
    inner: &str,
) -> String {
    let found = layout_idents
        .get(file)
        .zip(tree.layouts.iter().find(|layout| layout.file_path == file));
    let Some((ident, layout)) = found else {
        return format!(
            "compile_error!({:?})",
            format!(
                "fundamental_build: layout '{}' is in a route's chain but was not scanned and included",
                file.display()
            )
        );
    };
    let prefix = layout.url_prefix.as_str();
    let children = format!("::fundamental::web::slot({ident:?}, {prefix:?}, {inner})");
    match frame {
        Some(frame) => format!("{ident}::layout({frame}, {children})"),
        None => format!("{ident}::layout({children})"),
    }
}

/// `page` in the slot of its route: the innermost slot, identified by the route template.
pub(super) fn page_slot(route: &Route, page: &str) -> String {
    format!(
        "::fundamental::web::slot({path:?}, {path:?}, {page})",
        path = route.url_path
    )
}

#[cfg(test)]
mod tests {
    use super::super::page_gen::layout_idents;
    use super::*;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn tree_from(files: &[(&str, &str)]) -> (RouteTree, PathBuf) {
        let dir = TempDir::new().unwrap();
        for (rel, src) in files {
            let path = dir.path().join(rel);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(path, src).unwrap();
        }
        let tree = RouteTree::scan(dir.path()).unwrap();
        let path = dir.keep();
        (tree, path)
    }

    const LAYOUT: &str = "pub fn layout() {}";

    #[test]
    fn a_framed_layout_under_a_capture_is_slotted_at_its_prefix_with_the_frame_first() {
        let (tree, _dir) = tree_from(&[("teams/[team]/layout.rs", LAYOUT)]);
        let idents = layout_idents(&tree);
        let call = layout_call(
            &tree,
            &idents,
            Path::new("teams/[team]/layout.rs"),
            Some("__f0"),
            "inner",
        );
        assert_eq!(
            call,
            "__layout_0::layout(__f0, ::fundamental::web::slot(\"__layout_0\", \"/teams/{team}\", inner))"
        );
        syn::parse_str::<syn::Expr>(&call).expect("an expression");
    }

    #[test]
    fn a_layout_the_includes_lost_fails_the_build_rather_than_vanishing() {
        let (tree, _dir) = tree_from(&[("layout.rs", LAYOUT)]);
        let idents = BTreeMap::new();
        let call = layout_call(&tree, &idents, Path::new("layout.rs"), None, "inner");
        assert!(call.starts_with("compile_error!("), "{call}");
        assert!(call.contains("layout.rs"), "{call}");
        syn::parse_str::<syn::Expr>(&call).expect("still an expression");
    }

    #[test]
    fn a_layout_the_scan_never_saw_fails_the_build_rather_than_taking_the_root_depth() {
        let (tree, _dir) = tree_from(&[("layout.rs", LAYOUT)]);
        let mut idents = BTreeMap::new();
        idents.insert(Path::new("teams/[team]/layout.rs"), "__layout_9".to_owned());
        let call = layout_call(
            &tree,
            &idents,
            Path::new("teams/[team]/layout.rs"),
            None,
            "inner",
        );
        assert!(call.starts_with("compile_error!("), "{call}");
        assert!(!call.contains("slot("), "{call}");
        syn::parse_str::<syn::Expr>(&call).expect("still an expression");
    }
}
