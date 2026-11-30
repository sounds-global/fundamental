# A `fun` command's error is logged once, at the dispatch in `Cli::run`

A failed `fun` command is logged by the dispatch in `Cli::run` (`cli/src/cli.rs`), the one place
that handles a command's error before `main` reports it with `Ui::failure` and exits with its
code. `Cli::run` opens one `command` span carrying the verb (`migrate verify`) and the parsed
arguments as `?command`, and logs a returned `CliError` once inside it, at `error!`, with its
code and its whole source chain. A command's own `run` keeps its `#[instrument]` span but carries
no `err(...)`, and no command keeps a non-logging twin for another command to call: `fun package`
calls `build::run` and `fun migrate verify` calls `migrate::spawn::run`.

We decided this because the rule it replaces, an `err(Debug)` on every command's `run` span, had
to be remembered on about 30 functions and was missed on several (`fun keys`, `fun messages
check`, `fun authz`, some `fun migrate` verbs), whose failures were then never logged. It also
forced a non-logging twin wherever one command ran another, so the error was not logged twice.
Logging at the dispatch covers every command, present and future, in one place.

## Considered options

- **`err(Debug)` on each command's span** (the rule replaced): logs inside the command's own
  context, but relies on each command remembering it and needs a twin for every command another
  command calls.
- **Logging in `main`**: also one place, but outside any span, so the event would lose the verb
  and the arguments. The dispatch keeps them in the event's context after the command's own span
  has closed.

## Consequences

- The `command` field is the parsed arguments' `Debug`. No argument type holds a secret; one that
  ever does is held in `SecretString`, which redacts on `Debug`, so the field stays safe.
- A command that handles an error itself, without returning it, still logs it where it handles it,
  as `fun migrate verify` does for every failure after the first.
