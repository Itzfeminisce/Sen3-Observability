#!/usr/bin/env bash
set -euo pipefail

# Gives the next release its version and commits it, for release.yml.
#
#   changesets waiting            their bump (minor or patch), and their text
#                                 becomes the changelog entry
#   none, version never released  that version as it is: a run that failed
#                                 after this step is picked up where it stopped
#   none, version released        a patch bump
#
# RELEASED lists the versions already released, one tag (`v1.2.3`) per line.
# Prints the version. Everything else goes to stderr.

cd "$(dirname "$0")/.."

version() { node -p "require('./apps/server/package.json').version"; }
released() { grep -qxF "v$1" <<<"${RELEASED:-}"; }
# Top level only: changesets keeps consumed ones in subfolders. One that names
# only `docs` does not give Sen3 a version.
pending() { grep -lE '^"@rustrak/(server|dashboard|client|ui|plugin)":' .changeset/*.md || true; }

if [[ -z "$(pending)" ]]; then
  if ! released "$(version)"; then
    version
    exit 0
  fi
  printf -- '---\n"@rustrak/server": patch\n---\n\nFixes and small improvements.\n' >.changeset/release.md
fi

pnpm version-packages >&2

VERSION="$(version)"
if released "$VERSION"; then
  echo "v$VERSION is already released" >&2
  exit 1
fi

git add -A
git commit -qm "chore: release v$VERSION"
echo "$VERSION"
