# Error codes

Every variant of an error enum derived with `fundamental_macros::Error` carries a stable `code`, a
public promise (AGENTS.md, Errors). A crate numbers its codes in one sequence,
`<CRATE>_NNN`, across all of its error enums: find the highest code in the crate and continue
from it.

```rust
// crates/jobs: JobError holds JOBS_001..JOBS_019, so the next enum starts at JOBS_020.
#[error(code = "JOBS_020", message = "…", developer_message = "…", status = 500)]
Zero,
```

Give each fallible boundary its own enum (one matchable enum per fallible boundary, AGENTS.md),
so a caller never matches variants its call cannot return. The enums still share the crate's
sequence.

Avoid a sub-namespace such as `JOBS_INTERVAL_001`: it starts a second scheme for one crate, and a
code once released cannot be renamed.

Source: `crates/jobs/src/job_error.rs`, `crates/jobs/src/job_interval.rs`; checked 2026-12-10.
