# Doc links to a function its module shares a name with

Many modules here are named after the one function they hold (`imported_as.rs` holds
`imported_as`, re-exported by its parent). In the parent, a path like `super::imported_as` then
names both the module and the function, and rustdoc refuses the link as ambiguous. With
`RUSTDOCFLAGS="-D warnings"`, which CI's reference docs job and the parent-completion gate set,
that fails the build.

## Use

Say which one the link means: end a link to the function with `()`, and start a link to the
module with `mod@`.

```rust
/// Whether the file imports the item already comes from
/// [`imported_as`](super::imported_as()).
```

## Avoid

- A bare `super::name` link to a re-exported function whose module has the same name. It is
  ambiguous, and so is the short form `` [`name`] `` when both are in scope.
- Relying on `cargo doc` at the workspace root to catch this in the CLI. It documents only the
  umbrella crate, so run `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p fundamental_cli` after
  changing the CLI's doc comments.

## Source

rustdoc's "Linking to items by name" chapter, the section on namespaces and disambiguators
(https://doc.rust-lang.org/rustdoc/write-documentation/linking-to-items-by-name.html), and the
`broken_intra_doc_links` error it gives for an ambiguous link. Checked with rustdoc 1.96.0
(ac68faa20 2026-05-25), the toolchain `rust-toolchain.toml` pins, on 2026-12-11.
