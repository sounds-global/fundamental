#!/usr/bin/env bash
# Reads a change's paths, one per line, and exits 0 when every one is Markdown that no build reads,
# so CI's required checks can pass without building. Any other path, or no path at all, exits 1.
# See practices/github-actions/required-checks.md.
set -u

seen=0
while IFS= read -r path; do
  [ -n "$path" ] || continue
  seen=1
  case "$path" in
    # The umbrella crate's docs: `src/lib.rs` includes it, and its doctests run.
    README.md) exit 1 ;;
    crates/* | apps/* | cli/* | src/* | tests/* | benches/* | examples/*) exit 1 ;;
    *.md) ;;
    *) exit 1 ;;
  esac
done

[ "$seen" = 1 ]
