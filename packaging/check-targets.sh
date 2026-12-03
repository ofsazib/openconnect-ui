#!/usr/bin/env bash
# The release build job's one-target check (task 034.04, AC 5), run in the workspace root after
# `make release-adhoc`: with RELEASE_ARCH arm64 or x86_64 (closed list), target/<its triple>/release
# must be a directory and target/<the other triple> must not exist (only this job's architecture was
# compiled; packaging/check-zip.sh checks the app's binaries are single-arch).
# usage: bash packaging/check-targets.sh
# Prints `check-targets: only <triple>`. Exit: 0 ok; 1 a check failed (named); 2 RELEASE_ARCH unset
# or outside the list.
set -uo pipefail
case ${RELEASE_ARCH:-} in
arm64) own=aarch64-apple-darwin other=x86_64-apple-darwin ;;
x86_64) own=x86_64-apple-darwin other=aarch64-apple-darwin ;;
*)
	echo "check-targets: RELEASE_ARCH must be arm64 or x86_64" >&2
	exit 2
	;;
esac
if [ ! -d "target/$own/release" ] || [ -L "target/$own/release" ]; then
	echo "check-targets: target/$own/release is not a directory" >&2
	exit 1
fi
if [ -e "target/$other" ] || [ -L "target/$other" ]; then
	echo "check-targets: target/$other exists: this job builds only $own" >&2
	exit 1
fi
echo "check-targets: only $own"
