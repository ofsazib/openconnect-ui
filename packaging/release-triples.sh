#!/usr/bin/env bash
# Prints lib.sh release_triples (task 034.04): the Rust targets `make bundle` compiles, from
# RELEASE_ARCH (unset or empty: both; arm64 or x86_64: that one; any other value: exit 2).
set -uo pipefail
# shellcheck source=packaging/lib.sh
. "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
release_triples
