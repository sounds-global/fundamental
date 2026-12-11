#!/usr/bin/env bash
# Reads a change's paths, one per line, and exits 0 when every one is Markdown that no build reads,
# so CI's required checks can pass without building. Any other path, or no path at all, exits 1,
# and the reason (the first path that needs a build, or the empty change) goes to stderr.
# The case below is the whole list of what the build reads: a new Markdown file the build
# includes (an `include_str!` of a `.md` outside these folders) is added to it.
# See github-actions/required-checks in the shared practice notes (docs/agents/stack.md).
set -u

needs_build() {
  echo "$1" >&2
  exit 1
}

seen=0
while IFS= read -r path; do
  [ -n "$path" ] || continue
  seen=1
  case "$path" in
    # The umbrella crate's docs: `src/lib.rs` includes it, and its doctests run.
    README.md) needs_build "$path is the umbrella crate's docs, which the build reads." ;;
    crates/* | apps/* | cli/* | src/* | tests/* | benches/* | examples/*)
      needs_build "$path is under a folder the build reads." ;;
    *.md) ;;
    *) needs_build "$path is not Markdown." ;;
  esac
done

[ "$seen" = 1 ] || needs_build "The change lists no paths."
