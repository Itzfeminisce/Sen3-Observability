#!/usr/bin/env bash
# Fails if a migration that exists on the base ref was edited, renamed or
# deleted. sqlx checksums applied migrations, so any byte change stops every
# existing install from starting. Add a new migration instead.
set -euo pipefail
base="${1:?usage: check-migrations-frozen.sh <base-ref>}"
changed=$(git diff --name-status --diff-filter=MDRT "$base"...HEAD -- apps/server/migrations)
if [ -n "$changed" ]; then
  echo "Existing migrations must never change (sqlx checksums them). Add a new migration instead:"
  echo "$changed"
  exit 1
fi
echo "Existing migrations unchanged."
