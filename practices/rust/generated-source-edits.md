# Editing a developer's generated Rust source

`fun` edits files a developer owns (an app's `src/lib.rs`, a domain's `src/lib.rs`) after it wrote
them. It **reads** what a file means with `syn`, and **writes** by lines, so every line it did not
mean to touch stays byte for byte as the developer left it.

## Use

- To learn what a file declares (its top-level `use` items, a public glob re-export), parse it
  with `syn::parse_file` (the CLI's `syn` has the `full` feature) and walk `file.items`. A
  `use` tree is walked through `UseTree::Path` (a segment), `Name` (binds its ident, except
  `self`, which binds the last segment before it: `use a::{self};` binds `a`), `Rename` (binds
  the name after `as`), `Group` (each branch) and `Glob` (binds nothing you can name):

```rust
fn bind(tree: &UseTree, prefix: &mut Vec<String>, out: &mut Vec<(String, String)>) {
    match tree {
        UseTree::Path(p) => {
            prefix.push(p.ident.to_string());
            bind(&p.tree, prefix, out);
            prefix.pop();
        }
        UseTree::Name(n) if n.ident == "self" => {
            if let Some(last) = prefix.last() {
                out.push((last.clone(), prefix.join("::")));
            }
        }
        UseTree::Name(n) => {
            let path = [&prefix[..], &[n.ident.to_string()]].concat().join("::");
            out.push((n.ident.to_string(), path));
        }
        UseTree::Rename(r) => {
            let path = [&prefix[..], &[r.ident.to_string()]].concat().join("::");
            out.push((r.rename.to_string(), path));
        }
        UseTree::Group(g) => g.items.iter().for_each(|t| bind(t, prefix, out)),
        UseTree::Glob(_) => {}
    }
}
```

- To change the file, edit its lines (insert a `use` line after the last top-level one, rewrite
  the one line of a plain braced mount list) and write it once. When the text is not the plain
  shape the editor knows, leave the file alone, warn, and print the lines to paste.
- A file `syn` cannot parse is left alone with a warning: what it means is unknown. Keep the
  `syn::Error` and put where it failed in the warning (`error.span().start()` gives the line and
  the 0-based column; the crate needs `proc-macro2` with the `span-locations` feature for it).

## Avoid

- Deciding what a file imports by matching lines (`line.trim() == "use a::B;"`): it misses
  `use a::{B, C};`, `use a::B as C;` and a `use` written over several lines.
- Writing a file back from `syn`'s tokens (`quote!`, `prettyplease`): it drops comments and the
  developer's formatting.

## Source

`cli/src/commands/generate/imported_as.rs` (the `UseTree` walk) and `cli/src/helpers/glob_of.rs`;
`syn` 2.0.117 (`syn::UseTree`, `syn::parse_file`,
<https://docs.rs/syn/2.0.117/syn/enum.UseTree.html>), `proc-macro2` 1.0.106 `Span::start`
(<https://docs.rs/proc-macro2/1.0.106/proc_macro2/struct.Span.html#method.start>); checked
2026-12-11.
