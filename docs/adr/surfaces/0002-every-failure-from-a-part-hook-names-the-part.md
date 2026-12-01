# Every failure from a part hook comes back wrapped in an `AppError` that names the part

`fundamental_app` calls a part's hooks only through `AddedPart`, which has one method per
`AppPart` hook. Each method runs in a span named for the hook with the part's type name as its
`part` field, and each failure comes back as an `AppError` naming the part, with the part's own
error kept as its `source`:

- `prepare`: `PreparationFailed` (`SERVE_015`)
- `background`: `BackgroundUnbuilt` (`SERVE_016`)
- `verifier`: `VerifierUnbuilt` (`SERVE_014`)
- `install`, `surfaces`, `probes`, `metrics` and `check`: `PartFailed { part, hook, source }`
  (`SERVE_017`, status 500, not retryable)

Nothing outside `added_part.rs` reads the part itself. A hook added to `AppPart` later gets a
method on `AddedPart` that follows the same rule.

We decided this because five hooks passed the part's `AnyError` up with `?`, so when one failed
the log said what went wrong but not which part failed. A span alone would not fix it: the error
is logged once, in `serve`, after the part's span has closed. Wrapping puts the part in the error
itself, so the one log line carries it with the whole cause chain.

## Considered options

- **Only a span naming the part**: the span is closed by the time `serve` logs the error, so the
  line would still not name the part.
- **One variant per hook**: every hook fails the same way for a caller, with the same status, so
  five codes would add nothing a caller could act on differently. One variant with a `hook` field
  does the job.
- **Renaming `PreparationFailed`, `BackgroundUnbuilt` and `VerifierUnbuilt` into the new
  variant**: it would break every caller matching on them, so they stay as they are.

## Consequences

- A caller that matched the part's own error from `App::serve` or `App::check` after an
  `install`, `surfaces`, `probes`, `metrics` or `check` failure now finds it as the `source` of
  `AppError::PartFailed`, one step down the chain; match `PartFailed` first, then walk the source.
