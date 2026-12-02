#!/usr/bin/env bash
# Release step 1 (task 034, docs/release.md): sets the workspace version to X.Y.Z.
# usage: scripts/bump-version.sh X.Y.Z   (run inside the workspace; cargo finds its root)
# Details and exit codes: scripts/release/bump-version.mjs.
set -euo pipefail
exec node "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/release/bump-version.mjs" "$@"
