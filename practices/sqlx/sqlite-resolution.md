# Resolving sqlx's SQLite driver beside rusqlite

A generated project's native app links SQLite through rusqlite, and its server through sqlx's
`sqlx-sqlite`. Both depend on `libsqlite3-sys`, which declares `links = "sqlite3"`, so cargo
picks one version of it for the whole workspace, and the workspace resolves only when the two
crates' ranges overlap.

## Use

- sqlx 0.9.1 or newer: its `sqlx-sqlite` accepts `libsqlite3-sys` below 0.41, which takes in
  the 0.39 rusqlite 0.41 asks for, so the workspace resolves with no patch.
- Before raising rusqlite or sqlx, compare the `libsqlite3-sys` requirement each new version
  lists under its dependencies on crates.io, then check in a project that uses both that one
  version serves them:

```sh
cargo tree -i libsqlite3-sys -e normal --depth 1
# libsqlite3-sys v0.39.1
# ├── rusqlite v0.41.1
# └── sqlx-sqlite v0.9.1
```

## Avoid

- A `[patch.crates-io]` for `sqlx-sqlite`, or a stub crate standing in for it: no version pair
  above needs one, and a patch naming a version cargo does not pick makes every cargo command
  warn that it "was not used in the crate graph". A patch pointing at a source that holds no
  `sqlx-sqlite` package stops the workspace resolving at all.

## Source

The dependencies of `sqlx-sqlite` 0.9.1 and `rusqlite` 0.41.1 on crates.io;
<https://docs.rs/sqlx/0.9/sqlx/>; checked 2026-12-11.
