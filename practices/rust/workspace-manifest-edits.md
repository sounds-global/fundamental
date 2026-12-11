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
  of that form, not a second static call: `list_workspace_members(root, members)` loads, lists
  and saves only when a member was added.
- Code that already holds a loaded manifest for another reason stages its edit there and saves
  it in its own write step: `DomainProvision::plan` loads the workspace manifest and `apply`
  saves the edits staged in it, so a refusal comes before anything is written.
- Leave a table the command does not own as it is: a `[patch.crates-io]` the developer (or an
  earlier `fun`) wrote stays byte-for-byte through every edit.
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
- Two static edits in one command (say the members, then a dependency): that is two loads and
  two saves, and a refusal in the second leaves the first written.
- A bare `bool` switching an edit on: pass an enum decided where the command knows what it
  brings, which also logs the branch that leaves the manifest alone.
- Writing a `[patch.crates-io]` for `sqlx-sqlite`: sqlx 0.9.1's `sqlx-sqlite` accepts
  `libsqlite3-sys` below 0.41, which takes in rusqlite 0.40's 0.38, so no project needs it, and
  a patch naming a version cargo does not pick makes every cargo command warn that it "was not
  used in the crate graph".

## Source

`cli/src/helpers/workspace_manifest.rs` and `cli/src/helpers/domain_provision.rs`, toml_edit
0.25; `cargo info sqlx-sqlite@0.9.1` and `cargo info rusqlite@0.40.1` for the `libsqlite3-sys`
ranges; checked 2026-12-11.
