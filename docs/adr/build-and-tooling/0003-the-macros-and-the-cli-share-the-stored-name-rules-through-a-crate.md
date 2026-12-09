# The macros and the CLI share the stored-name rules through a crate

`fun dev`, `fun build` and `fun names check` read an app's sources without building it, so they
need the rules the macros follow when they build it: the kinds of declaration with their word and
mount macro, the `names.lock` file name and line format, the marker name of a function, and the
mount list grammar (marker paths and at most one `retired = ["…"]`). Those rules live in
`fundamental_stored_names`, a small crate that is not a proc-macro crate, and both
`fundamental_macros` and `fundamental_cli` depend on it. The CLI does not re-derive the macros'
naming and grammar rules from source.

Each side keeps its own adapter over the crate: the macros turn a refusal into a compile error
with a span, the CLI into a `CliError` or an `UnknownMount`. How `#[job]`, `#[slice]` and
`#[projection]` take a name stays in each side's parser, because the macros read it with their
attribute parsers and the CLI from the attribute as written; the crate holds one table of
attributes and the names they give, and the tests of both sides read it.

We decided this because the CLI used to repeat each rule by hand, and nothing tied the copies
together. When the macros changed one, the CLI kept compiling and its tests kept passing, and the
first sign was a marker `fun` reported as unknown or a name in `names.lock` that the build never
mounted.

## Considered options

- **Keep the copies and pin them with tests on both sides**: no new crate, but each rule is still
  written twice and a test only catches the drift it was written for.
- **Have the CLI depend on `fundamental_macros`**: a proc-macro crate cannot export its helpers, and
  the CLI would build the whole macro stack to read a file.

## Consequences

- A rule about stored names changes in `fundamental_stored_names` and is tested there once; a
  change reaches the macros and the CLI together.
- The crate's public items are support for those two crates, documented as such, and are not part
  of the framework's API.
- A new mount macro or kind is added to the crate's `StoredNameKind`; neither side lists kinds,
  words or mount macro names of its own.
