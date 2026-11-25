#!/usr/bin/env bash
# Prints the bundle id, [workspace.metadata.app] bundle-id from cargo metadata (the workspace
# Cargo.toml is the one place it is written). `make helper-install` / `helper-uninstall` run it
# as the invoking user, before sudo (root's PATH under sudo has no cargo). Exit 1 when it is
# missing.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

cargo metadata --format-version 1 --no-deps --locked |
	node -e 'const m = JSON.parse(require("fs").readFileSync(0, "utf8"));
const id = m.metadata && m.metadata.app && m.metadata.app["bundle-id"];
if (typeof id !== "string" || id === "") { console.error("bundle-id: no [workspace.metadata.app] bundle-id in cargo metadata"); process.exit(1); }
console.log(id);'
