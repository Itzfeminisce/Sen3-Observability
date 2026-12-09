#!/usr/bin/env bash
# Fails if a migration that exists on the base ref was edited, renamed or
# deleted. sqlx checksums applied migrations, so any byte change stops every
# existing install from starting. Add a new migration instead. Restoring a file
# to bytes it already had earlier in history is allowed.
set -euo pipefail
base="${1:?usage: check-migrations-frozen.sh <base-ref>}"
bad=""
while IFS=$'\t' read -r status path _; do
  [ -z "${status:-}" ] && continue
  if [ "$status" = "M" ]; then
    head_blob=$(git rev-parse "HEAD:$path")
    restored=""
    for c in $(git log --format=%H "$base" -- "$path"); do
      if [ "$(git rev-parse "$c:$path" 2>/dev/null)" = "$head_blob" ]; then restored=1; break; fi
    done
    [ -n "$restored" ] && continue
  fi
  bad+="$status	$path"$'\n'
done < <(git diff --name-status --diff-filter=MDRT "$base"...HEAD -- apps/server/migrations)
if [ -n "$bad" ]; then
  echo "Existing migrations must never change (sqlx checksums them). Add a new migration instead:"
  printf '%s' "$bad"
  exit 1
fi
echo "Existing migrations unchanged."
