# AFK gate

The checks an unattended agent run (`/afk-tickets <parent>`) holds its work to. The run reads this
file from the default branch and refuses to start without it. Every command runs from the
repository root with `CARGO_BUILD_JOBS=4` set.

## Per-ticket gate

Run after each ticket, against the commits that ticket added.

The **touched crates** are the workspace crates that own a file the ticket changed. Their
**direct dependents** are the workspace crates that list a touched crate as a dependency
(`cargo metadata --format-version 1 --no-deps` gives both). `<crates>` below is one `-p <name>`
for each touched crate and each direct dependent.

```bash
cargo fmt --all -- --check
cargo clippy <crates> --all-targets -- -D warnings
cargo nextest run <crates>
```

When the ticket changed no crate (documentation only), the clippy and nextest commands are
skipped.

The workspace-wide clippy and the doctests are left to the parent-completion gate and to CI,
which runs both on every pull request.

## Parent-completion gate

Run once, when every ticket of the parent is closed, against the whole branch.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p fundamental_cli
cargo test --doc --workspace --all-features
```

The second `cargo doc` is there because the first, run at the root, documents only the umbrella
crate and misses the CLI.

## Never run

- `mdbook test` in any form: it links about 3 GB per core and freezes the machine.
- `cargo nextest run --workspace` during the per-ticket gate: it belongs to parent completion only.
- `cargo nextest run --profile ci` or `--profile release`, or any other run of the slow tests the
  default profile filters out (generated-project builds, store-backed suites, the browser test):
  they take tens of minutes and block every stage behind them. The one exception is a slow test
  the ticket itself added: run that test alone, by its exact name, to see it work:
  `cargo nextest run -p <crate> --ignore-default-filter -E 'test(=<name>)'`.

## Environment

Every session of a run and every gate command runs with these set. `AFK_REPO_HOME` is afk's
directory for this repository (`~/.afk/<repository>`). One target directory shared by every afk
worktree and run of the repository keeps the dependencies built: only the crates a ticket changes
build again. A run that starts while it holds more than `AFK_CACHE_CAP_GB` wipes it first, and
the next build starts cold.

`AFK_CI_COVERS` names the gate sections CI already runs in full. For such a section afk takes
CI's verdict on the commit (every check run on it passed) instead of running the section
locally, and runs it locally when CI has no verdict on the commit or a check run failed. CI's
`lint`, `test` and `docs` jobs run every command of the parent-completion gate.

```bash
CARGO_BUILD_JOBS=4
AFK_CACHE_DIR=$AFK_REPO_HOME/target
AFK_CACHE_CAP_GB=150
CARGO_TARGET_DIR=$AFK_CACHE_DIR
AFK_CI_COVERS="Parent-completion gate"
```

## Inner loop

What `afk check` runs while a session works, for the change from the ticket's base to the files
on disk, uncommitted ones included. The **changed crates** are the workspace crates that own a
changed file (`cargo metadata --format-version 1 --no-deps` maps files to crates). `<crates>` is
one `-p <name>` for each changed crate.

```bash
cargo fmt --all
cargo clippy <crates> --all-targets -- -D warnings
cargo nextest run --no-tests=pass <crates>
```

When the change touches no crate (documentation only), only `cargo fmt --all` runs.

## Never in a session

The workspace-wide checks are the gate's, which the run runs once after a session: a session
checks its work with `afk check` and runs single tests by name. The session hook refuses a
command that matches one of these patterns (`*` matches anything).

- `cargo clippy*--workspace*`
- `cargo nextest run*--workspace*`
- `cargo test*--workspace*`
- `cargo doc*--workspace*`
- `cargo publish*`
- `mdbook test*`
