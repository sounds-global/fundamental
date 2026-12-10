# Error codes

Every variant of an error enum derived with `fundamental_macros::Error` carries a stable `code`, a
public promise (AGENTS.md, Errors). A crate numbers its codes in one sequence,
`<CRATE>_NNN`, across all of its error enums: find the highest code in the crate and continue
from it. A crate with several error enums still shares one sequence among them.

```rust
// crates/jobs: JobError holds JOBS_001..JOBS_019, so the next enum starts at JOBS_020.
#[error(code = "JOBS_020", message = "…", developer_message = "…", status = 500)]
Zero,
```

Avoid a sub-namespace such as `JOBS_INTERVAL_001`: it starts a second scheme for one crate, and a
code once released cannot be renamed.

Source: `crates/jobs/src/job_error.rs`, `crates/jobs/src/job_interval.rs`, with the `Error`
derive of `fundamental_macros` 0.1.0; checked 2026-12-10.
