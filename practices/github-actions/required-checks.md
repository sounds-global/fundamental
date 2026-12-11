# Required checks and a change that builds nothing

`main`'s ruleset requires checks by their names: `sign-off`, `format and lints`, `tests`,
`reference docs`, `every browser build compiles`, `every crate's messages`,
`instruction counts within the baseline` and `native surfaces (ubuntu-latest)`. A change that
cannot affect a build (Markdown outside every build input) still has to get each of them green,
so each one decides early and reports success without building.

## What to use

- A first job, `changes`, calls the reusable workflow `.github/workflows/changes.yml`, the one
  place the decision lives. It checks the code out with its history and pipes
  `git diff --name-only --no-renames <base>...<head>` (the change against the merge base) into
  `.github/scripts/docs-only.sh`. It outputs `code=false` only for a pull request whose every
  path passes that script; a push and a manual run always get `code=true`.
- Every way to `code=true` is logged with its reason: the event that is not a pull request, a
  failed `git diff` (a `::warning::`, never swallowed in a pipe), or the first path that needs a
  build, which `docs-only.sh` names on stderr.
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

`.github/workflows/changes.yml`, `.github/workflows/ci.yml`, `.github/workflows/native.yml` and
`.github/scripts/docs-only.sh`, as of commit `7860007`, with `actions/checkout@v4` on
GitHub-hosted `ubuntu-latest` (Ubuntu 24.04) runners. GitHub Actions documentation (GitHub.com,
not Enterprise Server), "Using conditions to control job execution",
<https://docs.github.com/en/actions/writing-workflows/choosing-when-your-workflow-runs/using-conditions-to-control-job-execution>:
"A job that is skipped will report its status as "Success". It will not prevent a pull request
from merging, even if it is a required check." Reusable workflows and their outputs:
<https://docs.github.com/en/actions/sharing-automations/reusing-workflows>. Checked 2026-12-11.
