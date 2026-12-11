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
- Several edits of one command go in one write step: `register_in_workspace` in
  `fun add domain` loads the manifest, lists the domain in `members`, declares it in
  `[workspace.dependencies]` and saves once, after every refusal the command can make.
- Code that only asks the manifest something (`declares_workspace_dependency`) loads it and
  never saves it.
- A command leaves every table it does not own byte-for-byte: an edit of `members` keeps a
  `[patch.crates-io]` or `[profile.*]` the developer wrote exactly as it was.
- Save only when something changed, so a manifest that already holds the entry stays
  byte-for-byte the same, and report the edit on the `Ui` after the save, never before it.
- A new table is written after the others. Give it a blank line before its header with
  `decor_mut().set_prefix("\n")`, and mark a parent made only to hold it implicit
  (`set_implicit(true)`), so `[parent.child]` is written and not an empty `[parent]`.

```rust
let mut workspace = WorkspaceManifest::load(root)?;
workspace.ensure_workspace_member(domain.dir())?;
workspace.declare_workspace_path_dependency(domain.package(), domain.dir())?;
workspace.save()?;
```

## Avoid

- Writing the manifest as text (`format!` and `fs::write`) once it exists: it loses what the
  developer wrote, and a table header written twice makes the file invalid TOML.
- Saving unconditionally after an edit that may change nothing: re-serialising is not
  guaranteed to keep every byte.
- Two static edits in one command (say the members, then a dependency): that is two loads and
  two saves, and a refusal in the second leaves the first written.
- A bare `bool` switching how an edit is made: pass an enum naming each way, as
  `CrateManifest::ensure_crate_feature` takes `FeatureListGrowth::FirstInExisting` (edit only a
  list the developer already wrote) or `FeatureListGrowth::Appended` (write the list when it is
  not there).
- A `[patch.crates-io]` for sqlx's SQLite driver: see `practices/sqlx/sqlite-resolution.md`.

## Source

`cli/src/helpers/workspace_manifest.rs`, `cli/src/commands/add/domain.rs` and
`cli/src/helpers/feature_list_growth.rs`, toml_edit 0.25; checked 2026-12-11.
