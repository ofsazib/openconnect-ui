#!/usr/bin/env bash
# `make bundle-openconnect` (task 031): copies Homebrew's openconnect, every non-system dylib its
# load commands name (recursively), its vpnc-script, packaging/vpnc-wrapper.sh and
# packaging/gnutls-config (task 031.02) into a self-contained tree, and writes the
# third-party notices. Written for bash 3.2 and macOS tools; make runs it as the build user (it
# needs no root; make helper-install runs it before sudo).
#
# usage: bash packaging/bundle-openconnect.sh --out <dir> --notices <file> [--prefix <dir>]
#        bash packaging/bundle-openconnect.sh --formulae [--prefix <dir>]
#
# --formulae (task 034.04, the Guard 4 closure for scripts/release/brew-closure.mjs): the same source
# detection and load-graph walk as below, then prints the formula <f> of each walked file
# (<brew>/Cellar/<f>/<v>/…), sorted and unique, one per line, and exits 0; it writes no tree and no
# notices and does not read OCUI_BREW_SNAPSHOT. No Homebrew openconnect → nothing on stdout, exit 0.
# Every walk refusal below → exit 1 (a non-system dylib outside <brew>/Cellar/<f>/<v>/ has no formula
# to name).
#
# Source (closed list, first that exists): <prefix>/opt/homebrew/bin/openconnect, else
# <prefix>/usr/local/bin/openconnect (PATH is not read); <brew> is the directory above its bin/.
# Neither → prints `bundle-openconnect: skipped: no Homebrew openconnect at /opt/homebrew or
# /usr/local`, removes <out> and <notices> (no stale tree) and exits 0. Its realpath must be a
# regular executable under <brew>/Cellar/openconnect/<version>/.
#
# Load graph: each Mach-O's load commands are read per slice (packaging/lib.sh macho_commands);
# a command kind outside BUNDLE_LOAD_CMDS plus LC_RPATH fails. Each dependency path is one of
# (closed list):
#   system      lib.sh system_path (under /usr/lib/ or /System/Library/Frameworks/, components
#               [A-Za-z0-9._+-]+, no ./.. part) → kept;
#   brew        an absolute path under <brew>/ whose realpath is under <brew>/Cellar/<f>/<v>/ → bundled;
#   @rpath/<x>  each LC_RPATH of the loading file in order (an absolute path under <brew>/,
#               @loader_path/… or @executable_path/…, resolved against the original file); the
#               first existing <rpath>/<x> under <brew>/Cellar/ → bundled; none → `missing rpath
#               target`;
#   @loader_path/… or @executable_path/…  resolved against the original file (the executable is
#               openconnect), must land under <brew>/Cellar/ → bundled;
# anything else fails, naming it. A bundled dylib's name is the basename of its realpath; it must
# pass lib.sh lib_name_ok (a framework binary, a .so or a 129-byte name fails); two realpaths with
# one basename fail; at most 253 dylibs.
#
# Output tree <out>: bin/openconnect (0755), lib/<name> (0644), etc/vpnc-script (<brew>/etc/vpnc/
# vpnc-script, realpath a regular file under <brew>/; 0755), etc/vpnc-wrapper
# (packaging/vpnc-wrapper.sh; 0755), etc/gnutls-config (packaging/gnutls-config, a regular file
# whose every line is empty or starts with `#`; 0644; task 031.02). install_name_tool rewrites each bundled dependency to
# @loader_path/../lib/<n> (binary) or @loader_path/<n> (dylib), each dylib id to @loader_path/<n>,
# and deletes every LC_RPATH; lib.sh patch_paths overwrites each compiled-in path string that
# matches a `patch` row of packaging/bundled-paths.txt with /System/ocui-none (NUL padded: p11-kit's
# config and module paths, gnutls' pkcs11.conf, CA file and priority file (task 031.02),
# openconnect's default vpnc-script); then each
# Mach-O is ad-hoc signed (arm64 needs a signature to run). The tree must then pass lib.sh
# check_load_graph, check_imports (packaging/bundled-imports.txt) and check_paths (every run holding
# a `/` in any section of a bundled Mach-O but its listed code sections (lib.sh CODE_SECTIONS), split
# at bytes outside 0x20-0x7e, is as a whole
# /System/ocui-none or a lib.sh system_path, a `keep` row of packaging/bundled-paths.txt, or plain
# (lib.sh PLAIN_AWK, task 034.02)).
#
# Notices <notices>: packaging/third-party-header.md, then one table row per bundled file:
# `| <file> | <component> | <version> | <licence> | <source> |`. A Homebrew file's component is
# its formula <f> and its version the Cellar directory <v>; `<brew>/bin/brew info --json=v2` (or, with OCUI_BREW_SNAPSHOT set, the snapshot below) gives
# the formula's licence, stable version and source URL. The licence must equal the formula's row
# in packaging/bundled-licences.txt (a missing row or another expression fails, naming both) and
# <v> without a `_<revision>` suffix must equal the stable version. etc/vpnc-script and
# etc/vpnc-wrapper and etc/gnutls-config take their rows (vpnc-script, openconnect-ui,
# openconnect-ui) from that file.
#
# Snapshot (release builds, task 034.03): with OCUI_BREW_SNAPSHOT set, checked first, before the
# Homebrew detection: the name must match ^[a-z0-9][a-z0-9-]*\.json$, RUNNER_TEMP must be an
# absolute directory, and $RUNNER_TEMP/$OCUI_BREW_SNAPSHOT a regular, non-symlink, non-empty file
# from which plutil reads formulae.0.name (else exit 1); it is then the only source of licence,
# version (task 034.05: the lock's version, written by scripts/release/brew-install.mjs) and source
# URL, and `brew` is not run. Unset: `brew info` as above.
#
# Exit: 0 written or skipped; 1 refused or failed (<out> and <notices> removed); 2 usage.
set -euo pipefail
PACKAGING_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=packaging/lib.sh
. "$PACKAGING_DIR/lib.sh"

usage() {
	echo "usage: bash packaging/bundle-openconnect.sh --out <dir> --notices <file> [--prefix <dir>] | --formulae [--prefix <dir>]" >&2
	exit 2
}

OUT="" NOTICES="" PREFIX="" FORMULAE_ONLY=0
while [ $# -gt 0 ]; do
	case $1 in
	--formulae)
		FORMULAE_ONLY=1
		shift
		;;
	--out | --notices | --prefix)
		[ $# -ge 2 ] && [ -n "$2" ] || usage
		case $1 in
		--out) OUT=$2 ;;
		--notices) NOTICES=$2 ;;
		--prefix) PREFIX=$2 ;;
		esac
		shift 2
		;;
	*) usage ;;
	esac
done
if [ "$FORMULAE_ONLY" -eq 1 ]; then
	[ -z "$OUT" ] && [ -z "$NOTICES" ] || usage
else
	[ -n "$OUT" ] && [ -n "$NOTICES" ] || usage
fi

DONE=0
WORK=""
cleanup() {
	[ -z "$WORK" ] || rm -rf -- "$WORK"
	if [ "$DONE" -eq 0 ] && [ "$FORMULAE_ONLY" -eq 0 ]; then
		rm -rf -- "$OUT"
		rm -f -- "$NOTICES"
	fi
}
trap cleanup EXIT

die() {
	echo "bundle-openconnect: $*" >&2
	exit 1
}

# The release build's formula snapshot (task 034.03): the name is checked character by character
# against a listed set (no locale-dependent range), so the path stays directly in RUNNER_TEMP.
SNAP=""
if [ "$FORMULAE_ONLY" -eq 0 ] && [ -n "${OCUI_BREW_SNAPSHOT+x}" ]; then
	snap_name=$OCUI_BREW_SNAPSHOT
	snap_stem=${snap_name%.json}
	case $snap_stem in
	"$snap_name" | "" | [!abcdefghijklmnopqrstuvwxyz0123456789]* | *[!abcdefghijklmnopqrstuvwxyz0123456789-]*)
		die "OCUI_BREW_SNAPSHOT '$snap_name' is not a file name in the job's temp dir"
		;;
	esac
	case ${RUNNER_TEMP-} in
	/*) [ -d "$RUNNER_TEMP" ] || die "RUNNER_TEMP '$RUNNER_TEMP' is not an absolute directory" ;;
	*) die "RUNNER_TEMP '${RUNNER_TEMP-}' is not an absolute directory" ;;
	esac
	SNAP="$RUNNER_TEMP/$snap_name"
	[ -f "$SNAP" ] && [ ! -L "$SNAP" ] ||
		die "brew snapshot $SNAP is missing, a symlink or not a regular file (run scripts/release/brew-install.mjs install first)"
	[ -s "$SNAP" ] && plutil -extract formulae.0.name raw -o - "$SNAP" >/dev/null 2>&1 ||
		die "brew snapshot $SNAP is malformed or empty"
fi

BREW=""
for b in "$PREFIX/opt/homebrew" "$PREFIX/usr/local"; do
	if [ -e "$b/bin/openconnect" ] || [ -L "$b/bin/openconnect" ]; then
		BREW=$b
		break
	fi
done
if [ -z "$BREW" ] && [ "$FORMULAE_ONLY" -eq 1 ]; then
	DONE=1
	echo "bundle-openconnect: no Homebrew openconnect at /opt/homebrew or /usr/local: no formulae" >&2
	exit 0
fi
if [ -z "$BREW" ]; then
	rm -rf -- "$OUT"
	rm -f -- "$NOTICES"
	DONE=1
	echo "bundle-openconnect: skipped: no Homebrew openconnect at /opt/homebrew or /usr/local"
	exit 0
fi
BREW_REAL=$(/bin/realpath "$BREW") || die "cannot resolve $BREW"
PATHS_BREW=$BREW
CELLAR="$BREW_REAL/Cellar/"

OC_REAL=$(/bin/realpath "$BREW/bin/openconnect" 2>/dev/null) || die "$BREW/bin/openconnect does not resolve"
case $OC_REAL in
"$CELLAR"openconnect/*/*) ;;
*) die "$BREW/bin/openconnect does not resolve into $CELLAR""openconnect/" ;;
esac
if [ -L "$OC_REAL" ] || [ ! -f "$OC_REAL" ] || [ ! -x "$OC_REAL" ]; then
	die "$OC_REAL is not a regular executable file"
fi
EXE_DIR=${OC_REAL%/*}

if [ "$FORMULAE_ONLY" -eq 0 ]; then
	rm -rf -- "$OUT"
	rm -f -- "$NOTICES"
fi
WORK=$(/usr/bin/mktemp -d "${TMPDIR:-/tmp}/ocui-bundle-oc.XXXXXX")

# The files to bundle: parallel arrays of realpaths and names; index 0 is the binary.
REALS=("$OC_REAL")
NAMES=(openconnect)
# One line per rewrite: `<file index><TAB><old dependency><TAB><target index>`.
EDITS="$WORK/edits"
: >"$EDITS"

index_of() {
	local want=$1 i
	for ((i = 0; i < ${#REALS[@]}; i++)); do
		if [ "${REALS[$i]}" = "$want" ]; then
			echo "$i"
			return 0
		fi
	done
	return 1
}

# The realpath of an existing file under <brew>/Cellar/, or nothing.
cellar_real() {
	local r
	r=$(/bin/realpath "$1" 2>/dev/null) || return 1
	case $r in "$CELLAR"*/*/*) ;; *) return 1 ;; esac
	[ -f "$r" ] && [ ! -L "$r" ] || return 1
	echo "$r"
}

# <path> with a leading @loader_path / @executable_path resolved against <file>.
resolve_at() {
	local p=$1 file=$2
	case $p in
	@loader_path/*) echo "${file%/*}/${p#@loader_path/}" ;;
	@executable_path/*) echo "$EXE_DIR/${p#@executable_path/}" ;;
	*) echo "$p" ;;
	esac
}

# Adds a dependency realpath to the bundle (when new) and sets ADDED to its index.
ADDED=""
add_lib() {
	local r=$1 name i
	if i=$(index_of "$r"); then
		ADDED=$i
		return 0
	fi
	name=${r##*/}
	lib_name_ok "$name" || die "$r: bundled name $name is not a dylib name ([A-Za-z0-9][A-Za-z0-9._+-]{0,127}.dylib)"
	for ((i = 1; i < ${#NAMES[@]}; i++)); do
		[ "${NAMES[$i]}" != "$name" ] || die "two libraries named $name: ${REALS[$i]} and $r"
	done
	[ "${#REALS[@]}" -le 253 ] || die "more than 253 dylibs to bundle"
	REALS+=("$r")
	NAMES+=("$name")
	ADDED=$((${#REALS[@]} - 1))
}

walk_one() {
	local idx=$1 file=${REALS[$1]} cmd val target rp hit
	local -a deps=() rpaths=()
	otool -arch all -l "$file" >/dev/null 2>&1 || die "$file is not a Mach-O"
	while IFS=$'\t' read -r cmd val; do
		case " $BUNDLE_LOAD_CMDS LC_RPATH " in
		*" $cmd "*) ;;
		*) die "$file: load command $cmd is not allowed" ;;
		esac
		case $cmd in
		LC_LOAD_DYLIB | LC_LOAD_WEAK_DYLIB | LC_REEXPORT_DYLIB) deps+=("$val") ;;
		LC_RPATH) rpaths+=("$val") ;;
		esac
	done < <(macho_commands "$file")
	for val in ${deps[@]+"${deps[@]}"}; do
		if system_path "$val"; then
			continue
		fi
		target=""
		case $val in
		@rpath/*)
			for rp in ${rpaths[@]+"${rpaths[@]}"}; do
				case $rp in
				@loader_path/* | @executable_path/* | "$BREW"/* | "$BREW_REAL"/*) ;;
				*) die "$file: rpath $rp is outside $BREW" ;;
				esac
				if hit=$(cellar_real "$(resolve_at "$rp" "$file")/${val#@rpath/}"); then
					target=$hit
					break
				fi
			done
			[ -n "$target" ] || die "$file: missing rpath target for $val"
			;;
		@loader_path/* | @executable_path/*)
			target=$(cellar_real "$(resolve_at "$val" "$file")") || die "$file: $val does not resolve into $CELLAR"
			;;
		"$BREW"/* | "$BREW_REAL"/*)
			target=$(cellar_real "$val") || die "$file: $val does not resolve into $CELLAR"
			;;
		*) die "$file: loads $val (not a system path or a Homebrew path)" ;;
		esac
		add_lib "$target"
		printf '%s\t%s\t%s\n' "$idx" "$val" "$ADDED" >>"$EDITS"
	done
}

i=0
while [ "$i" -lt "${#REALS[@]}" ]; do
	walk_one "$i"
	i=$((i + 1))
done

if [ "$FORMULAE_ONLY" -eq 1 ]; then
	for r in "${REALS[@]}"; do
		rest=${r#"$CELLAR"}
		echo "${rest%%/*}"
	done | LC_ALL=C sort -u
	DONE=1
	exit 0
fi

mkdir -p "$OUT/bin" "$OUT/lib" "$OUT/etc"
out_path() {
	if [ "$1" -eq 0 ]; then echo "$OUT/bin/openconnect"; else echo "$OUT/lib/${NAMES[$1]}"; fi
}
for ((i = 0; i < ${#REALS[@]}; i++)); do
	dest=$(out_path "$i")
	/bin/cp "${REALS[$i]}" "$dest"
	if [ "$i" -eq 0 ]; then chmod 0755 "$dest"; else chmod 0644 "$dest"; fi
	chmod u+w "$dest"
done

for ((i = 0; i < ${#REALS[@]}; i++)); do
	dest=$(out_path "$i")
	args=()
	while IFS=$'\t' read -r from old to; do
		[ "$from" = "$i" ] || continue
		if [ "$i" -eq 0 ]; then
			args+=(-change "$old" "@loader_path/../lib/${NAMES[$to]}")
		else
			args+=(-change "$old" "@loader_path/${NAMES[$to]}")
		fi
	done <"$EDITS"
	[ "$i" -eq 0 ] || args+=(-id "@loader_path/${NAMES[$i]}")
	while IFS=$'\t' read -r cmd val; do
		[ "$cmd" != LC_RPATH ] || args+=(-delete_rpath "$val")
	done < <(macho_commands "$dest")
	if [ ${#args[@]} -gt 0 ]; then
		install_name_tool "${args[@]}" "$dest" 2>"$WORK/int.err" || {
			cat "$WORK/int.err" >&2
			die "install_name_tool failed on ${dest#"$OUT"/}"
		}
	fi
	[ "$i" -eq 0 ] || chmod 0644 "$dest"
	if ! problems=$(patch_paths "$dest" "${dest#"$OUT"/}" "$PACKAGING_DIR/bundled-paths.txt"); then
		printf '%s\n' "$problems" >&2
		die "a compiled-in path of ${dest#"$OUT"/} cannot be neutralised"
	fi
	codesign --force --sign - --timestamp=none "$dest" 2>/dev/null || die "codesign failed on ${dest#"$OUT"/}"
done

SCRIPT_SRC="$BREW/etc/vpnc/vpnc-script"
script_real=$(/bin/realpath "$SCRIPT_SRC" 2>/dev/null) || die "vpnc-script missing ($SCRIPT_SRC)"
case $script_real in "$BREW_REAL"/*) ;; *) die "vpnc-script resolves outside $BREW ($script_real)" ;; esac
[ -f "$script_real" ] && [ ! -L "$script_real" ] || die "vpnc-script is not a regular file ($script_real)"
/bin/cp "$script_real" "$OUT/etc/vpnc-script"
chmod 0755 "$OUT/etc/vpnc-script"
WRAPPER_SRC="$PACKAGING_DIR/vpnc-wrapper.sh"
[ -f "$WRAPPER_SRC" ] && [ ! -L "$WRAPPER_SRC" ] || die "vpnc-wrapper missing or not a regular file ($WRAPPER_SRC)"
/bin/cp "$WRAPPER_SRC" "$OUT/etc/vpnc-wrapper"
chmod 0755 "$OUT/etc/vpnc-wrapper"
GNUTLS_CONFIG_SRC="$PACKAGING_DIR/gnutls-config"
[ -f "$GNUTLS_CONFIG_SRC" ] && [ ! -L "$GNUTLS_CONFIG_SRC" ] || die "gnutls-config missing or not a regular file ($GNUTLS_CONFIG_SRC)"
if LC_ALL=C grep -q -v -E '^(#.*)?$' "$GNUTLS_CONFIG_SRC"; then
	die "gnutls-config holds a line that is neither empty nor a comment ($GNUTLS_CONFIG_SRC)"
fi
/bin/cp "$GNUTLS_CONFIG_SRC" "$OUT/etc/gnutls-config"
chmod 0644 "$OUT/etc/gnutls-config"

if ! problems=$(check_load_graph "$OUT"); then
	printf '%s\n' "$problems" >&2
	die "the rewritten load graph is not inside the bundle"
fi
if ! problems=$(check_imports "$OUT" "$PACKAGING_DIR/bundled-imports.txt"); then
	printf '%s\n' "$problems" >&2
	die "a bundled file imports a runtime loader or exec call outside packaging/bundled-imports.txt"
fi
if ! problems=$(check_paths "$OUT" "$PACKAGING_DIR/bundled-paths.txt"); then
	printf '%s\n' "$problems" >&2
	die "a bundled file names a compiled-in path outside packaging/bundled-paths.txt"
fi

# Licences and notices.
MAP="$PACKAGING_DIR/bundled-licences.txt"
map_field() {
	awk -F'\t' -v c="$1" -v n="$2" '$1 !~ /^#/ && $1 == c { print $n; found = 1; exit } END { exit found ? 0 : 1 }' "$MAP"
}
formula_of() {
	local rest=${1#"$CELLAR"}
	echo "${rest%%/*}"
}
cellar_version_of() {
	local rest=${1#"$CELLAR"}
	rest=${rest#*/}
	echo "${rest%%/*}"
}
FORMULAE=()
for r in "${REALS[@]}"; do
	f=$(formula_of "$r")
	case " ${FORMULAE[*]-} " in *" $f "*) ;; *) FORMULAE+=("$f") ;; esac
done
if [ -n "$SNAP" ]; then
	INFO=$SNAP
	SRC="the brew snapshot"
else
	[ -x "$BREW/bin/brew" ] || die "$BREW/bin/brew is missing: cannot read the formulae's licences"
	INFO="$WORK/info.json"
	"$BREW/bin/brew" info --json=v2 "${FORMULAE[@]}" >"$INFO" 2>/dev/null || die "brew info failed"
	SRC="brew info"
fi
json() { plutil -extract "$1" raw -o - "$INFO" 2>/dev/null; }
ROWS="$WORK/rows"
: >"$ROWS"
for f in "${FORMULAE[@]}"; do
	k=0 found=""
	while name=$(json "formulae.$k.name"); do
		if [ "$name" = "$f" ]; then
			found=$k
			break
		fi
		k=$((k + 1))
	done
	[ -n "$found" ] || die "$SRC has no formula $f"
	licence=$(json "formulae.$found.license") || die "formula $f has no licence in $SRC"
	stable=$(json "formulae.$found.versions.stable") || die "formula $f has no stable version in $SRC"
	url=$(json "formulae.$found.urls.stable.url") || die "formula $f has no source URL in $SRC"
	want=$(map_field "$f" 2) || die "formula $f ($licence) has no row in packaging/bundled-licences.txt"
	[ "$want" = "$licence" ] || die "formula $f: licence '$licence' differs from packaging/bundled-licences.txt ('$want')"
	printf '%s\t%s\t%s\t%s\n' "$f" "$stable" "$licence" "$url" >>"$ROWS"
done

{
	cat "$PACKAGING_DIR/third-party-header.md"
	for ((i = 0; i < ${#REALS[@]}; i++)); do
		f=$(formula_of "${REALS[$i]}")
		v=$(cellar_version_of "${REALS[$i]}")
		IFS=$'\t' read -r _ stable licence url < <(awk -F'\t' -v f="$f" '$1 == f' "$ROWS")
		[ "${v%_*}" = "$stable" ] || die "formula $f: installed $v is not the stable $stable (brew upgrade $f)"
		if [ "$i" -eq 0 ]; then rel=bin/openconnect; else rel="lib/${NAMES[$i]}"; fi
		printf '| %s | %s | %s | %s | %s |\n' "$rel" "$f" "$v" "$licence" "$url"
	done
	oc_v=$(cellar_version_of "$OC_REAL")
	l=$(map_field vpnc-script 2) || die "vpnc-script has no row in packaging/bundled-licences.txt"
	s=$(map_field vpnc-script 3) || die "vpnc-script has no source in packaging/bundled-licences.txt"
	printf '| %s | %s | %s | %s | %s |\n' etc/vpnc-script vpnc-script "openconnect $oc_v formula resource" "$l" "$s"
	l=$(map_field openconnect-ui 2) || die "openconnect-ui has no row in packaging/bundled-licences.txt"
	s=$(map_field openconnect-ui 3) || die "openconnect-ui has no source in packaging/bundled-licences.txt"
	read -r _ app_version < <(bash "$PACKAGING_DIR/app-meta.sh")
	printf '| %s | %s | %s | %s | %s |\n' etc/vpnc-wrapper openconnect-ui "$app_version" "$l" "$s"
	printf '| %s | %s | %s | %s | %s |\n' etc/gnutls-config openconnect-ui "$app_version" "$l" "$s"
} >"$WORK/notices"
rows=$(grep -c '^| [be]' "$WORK/notices" || true)
lib_rows=$(grep -c '^| lib/' "$WORK/notices" || true)
[ "$lib_rows" -eq $((${#REALS[@]} - 1)) ] && [ "$rows" -eq 4 ] || die "THIRD-PARTY.md lacks a row for a bundled file"
mkdir -p "$(dirname "$NOTICES")"
/bin/cp "$WORK/notices" "$NOTICES"
DONE=1
echo "bundle-openconnect: $OUT ($((${#REALS[@]} + 3)) files), notices $NOTICES"
