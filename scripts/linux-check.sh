#!/usr/bin/env bash
# `make linux-check` (task 051, NFR-PLAT-004): checks the Linux stubs of the platform modules in
# an Ubuntu 24.04 container. Not part of `make check` (task 054 adds Linux CI).
#
# usage: bash scripts/linux-check.sh
#
# Steps:
#   1. docker: `LINUX_CHECK_DOCKER` when set (an absolute path to an executable regular file, else
#      exit 2; the test seam of scripts/tests/linux-check.test.mjs), else `docker` from the caller's
#      PATH (none → exit 2); resolved once, before PATH is fixed; every call uses that one path.
#   2. Docker context: the effective context `${DOCKER_CONTEXT:-kiri}` must be exactly `kiri`
#      (allow-list: `default`, OrbStack, `desktop-linux` and every other name are refused with
#      `linux-check: Docker context <name> is not allowed; use kiri` and exit 2, before any docker
#      call); `DOCKER_HOST` is unset for the script's calls, so the context decides.
#   3. One `docker run` of ubuntu:24.04 (pinned by digest) with the repo mounted read-only and a
#      cargo cache volume: installs pkg-config and libgtk-3-dev (what tray-icon's gtk-sys build
#      scripts probe) and libacl1-dev (exacl links libacl in the smoke's native build), the rust-toolchain.toml channel with target x86_64-unknown-linux-gnu, then
#      (a) `cargo check --workspace --locked --target x86_64-unknown-linux-gnu` with
#      PKG_CONFIG_ALLOW_CROSS=1 (nothing is linked for x86_64), and (b) a smoke of the binaries
#      built for the container's own architecture: each entry point's exit status and stderr line
#      (task 051's entry-point table), and no `panicked` in any stderr.
# Exit: 0 both steps passed; 2 usage, docker or context refused (before any docker call); any other
# non-zero status: a container step failed (cargo's or apt's status, or 1 for a failed smoke row).
# Needs network (the image, rustup, crates.io).
set -euo pipefail

refuse() {
	printf 'linux-check: %s\n' "$1" >&2
	exit 2
}

if [ "$#" -ne 0 ]; then
	refuse "usage: bash scripts/linux-check.sh"
fi

if [ -n "${LINUX_CHECK_DOCKER:-}" ]; then
	case "$LINUX_CHECK_DOCKER" in
	/*) ;;
	*) refuse "LINUX_CHECK_DOCKER must be an absolute path to an executable" ;;
	esac
	if [ ! -f "$LINUX_CHECK_DOCKER" ] || [ ! -x "$LINUX_CHECK_DOCKER" ]; then
		refuse "LINUX_CHECK_DOCKER must be an absolute path to an executable"
	fi
	docker_bin=$LINUX_CHECK_DOCKER
else
	docker_bin=$(command -v docker || true)
	[ -n "$docker_bin" ] || refuse "docker not found"
fi

PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH

context=${DOCKER_CONTEXT:-kiri}
if [ "$context" != "kiri" ]; then
	refuse "Docker context $context is not allowed; use kiri"
fi
export DOCKER_CONTEXT=kiri
unset DOCKER_HOST

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
toolchain=$(sed -n 's/^channel = "\([0-9.]*\)"$/\1/p' "$root/rust-toolchain.toml")
[ -n "$toolchain" ] || refuse "no channel in rust-toolchain.toml"

# ubuntu:24.04, pinned (multi-architecture index digest).
image="ubuntu@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391"

# The container's steps. Each smoke row: expected exit, then the stderr text it must contain
# ("" = any), then the command.
read -r -d '' inner <<'EOF' || true
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive CARGO_HOME=/cache/cargo RUSTUP_HOME=/cache/rustup
export PATH=/cache/cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin CARGO_TARGET_DIR=/cache/target
apt-get update -qq >/dev/null
apt-get install -y -qq ca-certificates curl gcc pkg-config libgtk-3-dev libacl1-dev >/dev/null
if [ ! -x /cache/cargo/bin/rustup ]; then
	curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o /tmp/rustup-init.sh
	sh /tmp/rustup-init.sh -y --profile minimal --default-toolchain none --no-modify-path >/dev/null
fi
rustup toolchain install "$TOOLCHAIN" --profile minimal --target x86_64-unknown-linux-gnu >/dev/null
echo "linux-check: cargo check --target x86_64-unknown-linux-gnu"
PKG_CONFIG_ALLOW_CROSS=1 cargo "+$TOOLCHAIN" check --workspace --locked --target x86_64-unknown-linux-gnu
echo "linux-check: native smoke"
cargo "+$TOOLCHAIN" build --locked -p agent -p helper -p cli -p ocui-test-support --bins
bin=/cache/target/debug
fail=0
row() {
	want=$1 text=$2; shift 2
	set +e
	"$@" >/dev/null 2>/tmp/err
	got=$?
	set -e
	if [ "$want" = nonzero ]; then
		[ "$got" -ne 0 ] && ok=1 || ok=0
	else
		[ "$got" -eq "$want" ] && ok=1 || ok=0
	fi
	if [ -n "$text" ] && ! grep -qF -- "$text" /tmp/err; then ok=0; fi
	if grep -q panicked /tmp/err; then ok=0; fi
	if [ "$ok" = 1 ]; then
		echo "ok   $* -> $got"
	else
		echo "FAIL $* -> $got: $(head -c 300 /tmp/err)"; fail=1
	fi
}
msg="not supported on this OS yet"
row 0 "" "$bin/helper" --help
row 2 "" "$bin/helper" --socket x
row 1 "helper: $msg" "$bin/helper" --allowed-uid 1000
row 1 "helper: $msg" "$bin/helper" --allowed-uid 1000 --test-killswitch-dir /tmp
row 1 "helper: $msg" "$bin/helper" --install-openconnect /tmp
row 2 "" "$bin/agent" --bogus
row 1 "" "$bin/agent" --ping-helper
row 1 "cannot create the event loop: $msg" "$bin/agent"
row 1 "cannot create the event loop: $msg" "$bin/agent" --self-test-quit
row nonzero "" "$bin/ocui" status
row nonzero "" "$bin/ocui" list
row 2 "xpc-probe: macOS only" "$bin/xpc-probe" ping x
exit "$fail"
EOF

exec "$docker_bin" run --rm \
	-e "TOOLCHAIN=$toolchain" \
	-v "$root:/src:ro" \
	-v ocui-linux-check-cache:/cache \
	-w /src \
	"$image" bash -c "$inner"
