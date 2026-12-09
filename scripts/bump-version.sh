#!/usr/bin/env bash
# Release step 1 (task 034, docs/release.md): sets the workspace version to X.Y.Z (Cargo.toml,
# Cargo.lock and, task 049, crates/it/Cargo.lock).
# usage: scripts/bump-version.sh X.Y.Z   (run inside the workspace; cargo finds its root)
# Details and exit codes: scripts/release/bump-version.mjs.
set -euo pipefail
exec node "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/release/bump-version.mjs" "$@"
