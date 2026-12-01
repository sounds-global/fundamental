# `CommandSpawn` is only for a program that could not start

`CliError::CommandSpawn` (`CLI_032`) means a program could not be started, and it keeps the
`io::Error` of the failed start as its cause. It is never wrapped around a failure after the
program started: a non-zero exit, output that cannot be read, or an answer that lacks what the
command needs. Those keep the calling command's own code, so `cargo_target_dir` answers
`CargoMetadataFailed` (`CLI_106`), `fun test` and `fun bench` answer `TestsDidNotRun`
(`CLI_060`) and `fun messages check` answers `MessagesUnreadable` (`CLI_076`).

All of the CLI's `cargo metadata` calls go through `helpers::cargo_metadata`, which returns one
small typed failure (could not start, exited non-zero with its code and standard error, or not
JSON), logs it at `debug!` and leaves each caller to map it and, where it handles it, log it once
with its chain. `MetadataFailure::into_cli_error` makes
the start failure `CommandSpawn` for every caller and hands the rest to the caller's own mapping.

We decided this because each code is documented in the changelog and matched by scripts, so
changing what a code means is a breaking change, and because a start failure is the same thing
whichever command hit it (the unification in #110), while what a failure after the start means
depends on what the command was reading metadata for.

## Considered options

- **One code for every `cargo metadata` failure**: one place to document, but it would change the
  code of three commands that scripts already match, and say less about what the command could not
  do.
- **Each command running `cargo metadata` itself** (what the CLI did): every command chose its own
  mapping, one dropped the failure silently, and one ignored the exit status so cargo's own error
  never reached the user.

## Consequences

- A new caller of `cargo metadata` uses the helper, maps a failure after the start to its own
  code, and logs it only where it handles it (a returned `CliError` is logged by whoever handles
  that); the helper itself logs only at `debug!`.
- A new code for a failure after a program started is the command's own, never `CommandSpawn`.
