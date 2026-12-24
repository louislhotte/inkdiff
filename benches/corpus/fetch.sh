#!/usr/bin/env bash
# Download a benchmark corpus into target/.
#
#   fetch.sh           manifest.txt into target/corpus
#   fetch.sh holdout   holdout.txt  into target/corpus-holdout
#
# Output: <directory>/<repo>__<path with / as _>/<NN>, oldest revision first.
# A corpus is pinned by commit, so every run produces the same files. It is
# not committed: it is a few megabytes of other projects' text.
set -euo pipefail

REVISIONS=26
here="$(cd "$(dirname "$0")" && pwd)"
root="$(git -C "$here" rev-parse --show-toplevel)"
if [[ $# -eq 0 ]]; then
  manifest="$here/manifest.txt"
  out="$root/target/corpus"
else
  manifest="$here/$1.txt"
  out="$root/target/corpus-$1"
fi
clones="$root/target/corpus-clones"
mkdir -p "$out" "$clones"

# </dev/null on the git calls: git must not swallow the lines the loops read.
grep -v '^#' "$manifest" | while read -r url commit path; do
  repo="$(basename "$url")"
  clone="$clones/$repo"
  if [[ ! -d "$clone" ]]; then
    # gc.auto=0: a background gc races with the on-demand blob fetches below.
    git clone --quiet --filter=blob:none --no-checkout -c gc.auto=0 "$url" "$clone" </dev/null
  fi
  dir="$out/${repo}__${path//\//_}"
  if [[ -d "$dir" ]]; then continue; fi
  mkdir -p "$dir.tmp" # an interrupted run's files are overwritten below
  # git lists newest first, so number downwards to end with the oldest at 00.
  # Only revisions that add or modify the file: a deletion has no content.
  n=$REVISIONS
  # `|| true`: head closes the pipe early, which would trip pipefail.
  { git -C "$clone" log --diff-filter=AM --format=%H "$commit" -- "$path" </dev/null || true; } |
    head -n "$REVISIONS" |
    while read -r rev; do
      n=$((n - 1))
      git -C "$clone" show "$rev:$path" > "$dir.tmp/$(printf '%02d' "$n")" </dev/null
    done
  mv "$dir.tmp" "$dir"
  echo "$dir: $(ls "$dir" | wc -l | tr -d ' ') revisions"
done
