# Required checks and a change that builds nothing

`main`'s ruleset requires checks by their names: `sign-off`, `format and lints`, `tests`,
`reference docs`, `every browser build compiles`, `every crate's messages`,
`instruction counts within the baseline` and `native surfaces (ubuntu-latest)`. A change that
cannot affect a build (Markdown outside every build input) still has to get each of them green,
so each one decides early and reports success without building.

## What to use

- A first job, `changes`, checks the code out with its history and pipes
  `git diff --name-only --no-renames <base>...<head>` (the change against the merge base) into
  `.github/scripts/docs-only.sh`. It outputs `code=false` only for a pull request whose every
  path passes that script; a push and a manual run always get `code=true`.
- Every required job keeps its name, lists `needs: changes`, runs with `if: ${{ !cancelled() }}`,
  sets `BUILD: ${{ needs.changes.outputs.code != 'false' }}` in its `env`, and gives every step
  `if: env.BUILD == 'true'` (joined with `&&` to a step's own condition). The job runs, does
  nothing and ends in success.
- A path is docs-only when it ends in `.md` and is no build input: nothing under `crates/`,
  `apps/`, `cli/`, `src/`, `tests/`, `benches/` or `examples/`, and not the root `README.md`
  (`src/lib.rs` includes it as the umbrella crate's docs, so its doctests run).

```yaml
  docs:
    name: reference docs
    needs: changes
    if: ${{ !cancelled() }}
    env:
      BUILD: ${{ needs.changes.outputs.code != 'false' }}
    steps:
      - if: env.BUILD != 'true'
        run: echo "Only Markdown outside the build changed; nothing to check."
      - if: env.BUILD == 'true'
        uses: actions/checkout@v4
```

## What to avoid

- `paths` or `paths-ignore` on the workflow: a workflow that does not start leaves its required
  checks pending, and the pull request never merges.
- A job-level `if:` that skips the job. A skipped job satisfies the ruleset, but its conclusion
  is `skipped`, not `success`, and a matrix job skipped this way keeps the unexpanded
  `${{ matrix.os }}` in its name, so `native surfaces (ubuntu-latest)` never reports.
- Deciding without `!cancelled()`: when `changes` fails, the default `success()` condition
  skips every job behind it. With `!cancelled()` the output is empty, `BUILD` is `true`, and
  everything runs.
- A new `.md` build input (an `include_str!` or `#[doc = include_str!(…)]` of a Markdown file
  outside the listed folders): add it to `docs-only.sh`, or the change that edits it skips the
  build that reads it.

## Where it comes from

`.github/workflows/ci.yml`, `.github/workflows/native.yml`, `.github/scripts/docs-only.sh`.
GitHub Actions documentation, "Using conditions to control job execution": "A job that is skipped
will report its status as "Success". It will not prevent a pull request from merging, even if it
is a required check." Checked 2026-12-11.
