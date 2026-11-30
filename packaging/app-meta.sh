#!/usr/bin/env bash
# Prints `<bundle id> <version>`: [workspace.metadata.app] bundle-id and the agent package's version
# from cargo metadata (the workspace Cargo.toml is the one place both are written). Used by
# bundle.sh and release.sh. Exit 1 when either is missing.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

cargo metadata --format-version 1 --no-deps --locked |
	node -e 'const m = JSON.parse(require("fs").readFileSync(0, "utf8"));
const agent = m.packages.find((p) => p.name === "agent");
const id = m.metadata && m.metadata.app && m.metadata.app["bundle-id"];
if (!agent || !id) { console.error("app-meta: no agent package or bundle-id in cargo metadata"); process.exit(1); }
console.log(id, agent.version);'
