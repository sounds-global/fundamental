# Editing a generated project's workspace manifest

A `fun` command that changes a project's root `Cargo.toml` goes through `WorkspaceManifest`
(`cli/src/helpers/workspace_manifest.rs`), a `toml_edit::DocumentMut` that keeps the developer's
comments, order and spacing. A member crate's manifest is a `CrateManifest` instead.

## Use

- One edit is one `ensure_*` method on the loaded manifest. It creates the tables it needs when
  absent, leaves an entry that is already there as it is (and logs that), and returns whether it
  changed anything. A table or entry of the wrong type is refused with `not_a_table` (`CLI_011`).
- A command reads the manifest once and writes it once (`load`, the edits, `save`), so a refused
  edit leaves the file as it was. A shared edit gets a static form taking the root, which does
  the load, the edit and the save for its callers; an edit some callers need too is a parameter
  of that form, not a second static call. `list_workspace_members(root, members, sqlx_sqlite,
  ui)` lists members and makes the `sqlx-sqlite` patch as a `SqlxSqlitePatch` (`Ensure` or
  `Leave`) says; a command holding its own loaded manifest calls `make_sqlx_sqlite_patch` on it.
- Code that already holds a loaded manifest for another reason stages its edit there and saves
  it in its own write step: `DomainProvision::plan_sqlx_sqlite_patch` stages the patch in the
  manifest `plan` loaded, and `apply` saves it, so a refusal comes before anything is written.
- Save only when something changed, so a manifest that already holds the entry stays
  byte-for-byte the same, and report the edit on the `Ui` after the save, never before it.
- A new table is written after the others. Give it a blank line before its header with
  `decor_mut().set_prefix("\n")`, and mark a parent made only to hold it implicit
  (`set_implicit(true)`), so `[parent.child]` is written and not an empty `[parent]`.

```rust
let mut workspace = WorkspaceManifest::load(root)?;
if workspace.ensure_some_entry()? {
    workspace.save()?;
    ui.status("added <the entry> to Cargo.toml");
}
```

## Avoid

- Writing the manifest as text (`format!` and `fs::write`) once it exists: it loses what the
  developer wrote, and a table header written twice makes the file invalid TOML.
- Saving unconditionally after an edit that may change nothing: re-serialising is not
  guaranteed to keep every byte.
- Two static edits in one command (say the members, then the patch): that is two loads and two
  saves, and a refusal in the second leaves the first written.
- A bare `bool` switching an edit on: pass `SqlxSqlitePatch`, decided where the command knows
  what it brings, which also logs the branch that leaves the patch alone.

## Source

`cli/src/helpers/workspace_manifest.rs` and `cli/src/helpers/domain_provision.rs`, toml_edit
0.25; checked 2026-12-11.
