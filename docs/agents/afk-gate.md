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
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run <crates>
cargo test --doc <crates>
```

When the ticket changed no crate (documentation only), the two test commands are skipped.

`cargo test --doc` takes only the crates of `<crates>` that have a library target. A crate with
none (a binary-only crate such as `fundamental_cli`) has no doctests, and cargo exits 101 with
`no library targets found` when asked for them, so it is left out of that command. When no crate
of `<crates>` has a library target, the command is skipped, and that is a pass.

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
