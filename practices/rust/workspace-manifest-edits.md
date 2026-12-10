# Editing a generated project's workspace manifest

A `fun` command that changes a project's root `Cargo.toml` goes through `WorkspaceManifest`
(`cli/src/helpers/workspace_manifest.rs`), a `toml_edit::DocumentMut` that keeps the developer's
comments, order and spacing. A member crate's manifest is a `CrateManifest` instead.

## Use

- One edit is one `ensure_*` method on the loaded manifest. It creates the tables it needs when
  absent, leaves an entry that is already there as it is, and returns whether it changed
  anything. A table or entry of the wrong type is refused with `not_a_table` (`CLI_011`).
- A command reads the manifest once and writes it once (`load`, the edits, `save`), so a refused
  edit leaves the file as it was. A shared edit gets a static form taking the root, as
  `list_workspace_members` and `add_sqlx_sqlite_patch` do.
- Save only when something changed, so a manifest that already holds the entry stays
  byte-for-byte the same, and report the edit on the `Ui` after the save, never before it.
- A new table is written after the others. Give it a blank line before its header with
  `decor_mut().set_prefix("\n")`, and mark a parent made only to hold it implicit
  (`set_implicit(true)`), so `[patch.crates-io]` is written and not an empty `[patch]`.
- A command that brings sqlx into a project (a SQL database, or a surface or code that needs it)
  calls `WorkspaceManifest::add_sqlx_sqlite_patch`, the one edit that writes the `sqlx-sqlite`
  line. `Engine::brings_sqlx` says which databases do.

```rust
let mut workspace = WorkspaceManifest::load(root)?;
if workspace.ensure_sqlx_sqlite_patch()? {
    workspace.save()?;
    ui.status("added the `sqlx-sqlite` patch to Cargo.toml");
}
```

## Avoid

- Writing the manifest as text (`format!` and `fs::write`) once it exists: it loses what the
  developer wrote, and a second `[patch.crates-io]` header makes the file invalid TOML.
- Saving unconditionally after an edit that may change nothing: re-serialising is not
  guaranteed to keep every byte.

## Source

`cli/src/helpers/workspace_manifest.rs` and `cli/src/commands/add/app.rs`, toml_edit 0.25;
checked 2026-12-11.
