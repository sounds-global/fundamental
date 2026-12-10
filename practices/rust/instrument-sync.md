# Spans on synchronous fallible operations

AGENTS.md (Observability) wants a span with the key inputs on every public operation, and a
refusal logged. On an `async fn`, `#[instrument(..., err(Debug))]` does both, as in
`crates/jobs/src/schedule_jobs.rs`.

On a synchronous `fn`, the `err(Debug)` expansion alone scores about 17 on clippy's
`cognitive_complexity`, past this workspace's limit of 15 (`cognitive_complexity = "warn"` in the
root `Cargo.toml`, `-D warnings` in the gate), even when the body is one line. Keep the span
without `err`, and raise the same error event from a small helper called inside it:

```rust
#[instrument(name = "jobs.next_occurrence", skip(self), fields(secs = self.secs, %instant))]
pub fn next_occurrence(self, instant: DateTime<Utc>) -> Result<DateTime<Utc>, JobOccurrenceError> {
    next_grid_instant(self.secs, instant)
        .ok_or_else(|| JobOccurrenceError::OutOfRange { /* … */ })
        .inspect_err(log_refusal)
}

fn log_refusal(refusal: &impl Debug) {
    error!(error = ?refusal);
}
```

Avoid `#[expect(clippy::cognitive_complexity)]` for this: the existing ones carry the reason
"readability baseline", a backlog of bodies too complex, not a pass for macro expansion. Avoid
dropping the span: a pure value operation is still a public operation.

Source: `crates/jobs/src/job_interval.rs` (`JobInterval::new`, `JobInterval::next_occurrence`),
tracing 0.1 `#[instrument]`, clippy 1.96; checked 2026-12-10.
