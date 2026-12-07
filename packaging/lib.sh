# shellcheck shell=bash
# Shared by sign.sh, dmg.sh and check-release.sh (sourced, never run). Written for bash 3.2.
#
# code_kind <file>   prints the kind of a regular file (closed list, first match wins):
#                      macho    `lipo -archs` reads it (the rule check-bundle.sh uses)
#                      script   its first two bytes are `#!`
#                      data     no execute bit (user, group or other)
#                      unknown  anything else: an executable that is neither of the first two
# walk_bundle <app>  classifies every entry under <app> (find, not following symlinks) into
#                    CODE_FILES (relative paths of macho and script files, and of data files
#                    under Contents/Helpers/, where codesign accepts only signed files: the
#                    bundled openconnect's etc/gnutls-config, task 031.02) and REFUSED (one
#                    message per entry outside the closed list):
#                      a directory named Contents, or below it with no `.` in its name or ending
#                      in .lproj → walked; any other directory → refused (nested bundle or
#                      unknown directory kind); a symlink → left to the app's seal; a regular
#                      file → by code_kind (unknown → refused); anything else (fifo, socket,
#                      device) → refused; any entry in the app root other than Contents → refused.
# flags_of            reads `codesign -d --verbose=2` output on stdin to its end and prints the
#                     flags (`0x…`) of the first CodeDirectory line that has them; exit 1 when
#                     there is no such field.
# developer_id_authority <codesign -d output>  exit 0 when the first Authority= line is a
#                     "Developer ID Application: " one.
# developer_id_signed <codesign -d output>  developer_id_authority and a Timestamp= line.
# hdiutil_run <args…> runs hdiutil; when it fails with "Resource temporarily unavailable" (EAGAIN:
#                     the disk-image service is busy with another image) it retries, at most 10
#                     runs, 1 s apart; any other failure returns at once. hdiutil's output goes to
#                     stderr only on the last failure; exit: hdiutil's last status.
# identifier_of <codesign -d output>  prints its `Identifier=` value (empty when there is none).
# team_of <codesign -d output>  prints its `TeamIdentifier=` value (empty when there is none).
# helper_team_line <line> <version>  prints the team id of a Helper `--version` line that is
#                     exactly `helper <version> (team-id <T>)`, `<T>` 10 characters of A-Z and 0-9
#                     or `none` (printed as `none`); exit 1 for any other line (task 030).
# check_app <adhoc|release> <app> <bundle id> <version> <build>
#                     the app items of check-release.sh (6–9, 13–15), each failure through the
#                     caller's `fail <message>`.
# Bundled openconnect (task 031):
# macho_commands <file>  one line per load command of every slice (`otool -arch all -l`, parsed
#                     per `Load command N` block): `<cmd><TAB><value>`, the value being the dylib
#                     name / rpath path / dylinker name of those commands and empty for the rest.
# system_path <path>  exit 0 when <path> starts with one of SEALED_PREFIXES (/usr/lib/,
#                     /System/Library/Frameworks/: the sealed system volume, letter case exact),
#                     every component is [A-Za-z0-9._+-]+ and not `.` or `..` (so no `//`), and
#                     there is no trailing `/`; exit 1 for anything else.
# lib_name_ok <name>  exit 0 for a bundled dylib name: [A-Za-z0-9][A-Za-z0-9._+-]{0,127}, ending
#                     .dylib (the manifest's LibName grammar, ocui_core::openconnect::copy).
# check_load_graph <tree>  prints one line per problem of a bundled tree (bin/openconnect,
#                     lib/*.dylib) and returns 1 when there is any: every load command of every
#                     slice is in BUNDLE_LOAD_CMDS (closed list; LC_RPATH is not in it); each
#                     LC_LOAD_DYLIB / LC_LOAD_WEAK_DYLIB / LC_REEXPORT_DYLIB is a system_path or
#                     `@loader_path/../lib/<n>` (bin/) / `@loader_path/<n>` (lib/) with <n> a
#                     lib_name_ok file in <tree>/lib; each dylib's LC_ID_DYLIB is
#                     `@loader_path/<its name>`; LC_LOAD_DYLINKER is /usr/lib/dyld.
# check_imports <tree> <allow-list>  prints one line per bundled Mach-O import (`nm -u -arch all`,
#                     one symbol per line, a `$<variant>` suffix stripped) that is in
#                     LOADER_SYMBOLS or EXEC_SYMBOLS (closed lists) and whose (file name, symbol)
#                     pair is not a row of <allow-list> (packaging/bundled-imports.txt); returns 1
#                     when there is any.
# path_strings / file_path_strings / path_candidate / path_classify / patch_paths / check_paths
#                     every run holding a `/` in the sections of the bundled Mach-Os (all but the
#                     listed code sections, CODE_SECTIONS, task 034.01; every slice of a universal
#                     file, by its magic, macho_kind, task 034.02) against
#                     packaging/bundled-paths.txt, a run that is plain (no install prefix and no
#                     path word, PLAIN_AWK, task 034.02) passing; a classify failure fails (task 031
#                     rounds 2-4; each described above its definition at the end of this file).
# Release builds (task 034):
# release_archs       prints the archs every app Mach-O must have, from RELEASE_ARCH (closed list):
#                     unset or empty → `arm64 x86_64` (the universal bundle); `arm64` → `arm64`;
#                     `x86_64` → `x86_64`; any other value → `release_archs: RELEASE_ARCH=<v> is
#                     not arm64 or x86_64` on stderr, exit 2.
# release_triples     prints the Rust targets a release build compiles, from release_archs (task
#                     034.04; same closed list and refusal): unset or empty → `aarch64-apple-darwin
#                     x86_64-apple-darwin`; `arm64` → `aarch64-apple-darwin`; `x86_64` →
#                     `x86_64-apple-darwin` (make bundle, helper-imports.sh --no-build, bundle.sh).
# required_min_macos <app>  prints the app's minimum macOS: the highest of 13.0 and every `minos`
#                     `vtool -show-build` lists for every slice of every regular file under
#                     <app>/Contents/Helpers/openconnect/ (none there → 13.0); a `minos` not of the
#                     form <digits>.<digits> → `required_min_macos: <rel> has minos '<m>'` on
#                     stderr, exit 1.

code_kind() {
	local f=$1 mode
	if lipo -archs "$f" >/dev/null 2>&1; then
		echo macho
		return
	fi
	if [ "$(LC_ALL=C head -c 2 "$f" 2>/dev/null)" = '#!' ]; then
		echo script
		return
	fi
	mode=$(stat -f %Lp "$f" 2>/dev/null) || mode=777
	if (((8#$mode & 8#111) == 0)); then
		echo data
	else
		echo unknown
	fi
}

walk_bundle() {
	local app=$1 path rel name
	CODE_FILES=()
	REFUSED=()
	while IFS= read -r -d '' path; do
		rel=${path#"$app"/}
		case $rel in
		Contents | Contents/*) ;;
		*)
			REFUSED+=("$rel: outside Contents")
			continue
			;;
		esac
		if [ -L "$path" ]; then
			continue
		elif [ -d "$path" ]; then
			name=${path##*/}
			case $name in
			*.lproj) ;;
			*.*) REFUSED+=("$rel: nested bundle or unknown directory kind (not signed by this script)") ;;
			esac
		elif [ -f "$path" ]; then
			case $(code_kind "$path") in
			macho | script) CODE_FILES+=("$rel") ;;
			data)
				case $rel in Contents/Helpers/*) CODE_FILES+=("$rel") ;; esac
				;;
			*) REFUSED+=("$rel: executable of unknown kind (not a Mach-O or a #! script)") ;;
			esac
		else
			REFUSED+=("$rel: not a regular file, directory or symlink")
		fi
	done < <(find "$app" -mindepth 1 -print0)
}

hdiutil_run() {
	local tries=0 status out
	while :; do
		status=0
		out=$(hdiutil "$@" 2>&1) || status=$?
		tries=$((tries + 1))
		if [ "$status" -eq 0 ]; then
			return 0
		fi
		case $out in
		*"Resource temporarily unavailable"*) [ "$tries" -lt 10 ] && { sleep 1; continue; } ;;
		esac
		printf '%s\n' "$out" >&2
		return "$status"
	done
}

flags_of() {
	# Reads to the end of its input (no early `exit`): codesign writes its -d report line by line,
	# so a reader that quit after the CodeDirectory line would kill it with SIGPIPE, and under
	# pipefail the caller's pipeline would fail (KF-021, task 047).
	awk '!found && $1 == "CodeDirectory" {
		for (i = 2; i <= NF; i++) if ($i ~ /^flags=0x[0-9a-fA-F]+/) {
			v = $i; sub(/^flags=/, "", v); sub(/\(.*$/, "", v); print v; found = 1; break
		}
	}
	END { exit found ? 0 : 1 }'
}

developer_id_authority() {
	printf '%s\n' "$1" | awk '
		/^Authority=/ && !seen { seen = 1; dev = (index($0, "Authority=Developer ID Application: ") == 1) }
		END { exit dev ? 0 : 1 }'
}

developer_id_signed() {
	developer_id_authority "$1" && printf '%s\n' "$1" | awk '/^Timestamp=/ { ts = 1 } END { exit ts ? 0 : 1 }'
}

identifier_of() {
	printf '%s\n' "$1" | awk 'index($0, "Identifier=") == 1 { print substr($0, 12); exit }'
}

team_of() {
	printf '%s\n' "$1" | awk 'index($0, "TeamIdentifier=") == 1 { print substr($0, 16); exit }'
}

helper_team_line() {
	local line=$1 version=$2 team
	case $line in *$'\n'* | *$'\r'*) return 1 ;; esac
	case $line in "helper $version (team-id "*")") ;; *) return 1 ;; esac
	team=${line#"helper $version (team-id "}
	team=${team%")"}
	if [ "$team" = none ]; then
		echo none
		return 0
	fi
	[ "${#team}" -eq 10 ] || return 1
	case $team in *[!ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789]*) return 1 ;; esac
	echo "$team"
}

# check_identifiers <app> <bundle id>: item 13. The app is signed as <bundle id>;
# Contents/MacOS/ocui (when present) as <bundle id>.cli; every other code file carries neither
# (only the Agent and the CLI may pass the Helper's peer requirement).
check_identifiers() {
	local app=$1 id=$2 exe rel got
	got=$(identifier_of "$(codesign -d --verbose=2 "$app" 2>&1)")
	[ "$got" = "$id" ] || fail "app: signing identifier is '$got', not $id"
	exe=$(plutil -extract CFBundleExecutable raw -o - "$app/Contents/Info.plist" 2>/dev/null) || exe=""
	for rel in ${CODE_FILES[@]+"${CODE_FILES[@]}"}; do
		[ "$rel" != "Contents/MacOS/$exe" ] || continue
		got=$(identifier_of "$(codesign -d --verbose=2 "$app/$rel" 2>&1)")
		if [ "$rel" = Contents/MacOS/ocui ]; then
			[ "$got" = "$id.cli" ] || fail "$rel: signing identifier is '$got', not $id.cli"
		elif [ "$got" = "$id" ] || [ "$got" = "$id.cli" ]; then
			fail "$rel: carries an allowed peer identifier ($got)"
		fi
	done
}

# check_helper_team <adhoc|release> <app> <version>: item 14. The Helper's `--version` line names
# the team id it was built with: a release needs one equal to the app's TeamIdentifier, an ad-hoc
# release needs `none` (a dev build; a team-id Helper would refuse the ad-hoc Agent).
check_helper_team() {
	local mode=$1 app=$2 version=$3 line team app_team
	line=$("$app/Contents/MacOS/helper" --version 2>/dev/null) || line=""
	if ! team=$(helper_team_line "$line" "$version"); then
		fail "Helper: --version line is not 'helper $version (team-id <team id or none>)'"
	elif [ "$mode" = release ]; then
		if [ "$team" = none ]; then
			fail "Helper: built without a team id (a dev build) in a release"
		else
			app_team=$(team_of "$(codesign -d --verbose=2 "$app" 2>&1)")
			[ "$team" = "$app_team" ] || fail "Helper: team id $team is not the app's $app_team"
		fi
	elif [ "$team" != none ]; then
		fail "Helper: an ad-hoc release's Helper must be a dev build (team-id none)"
	fi
}

# check_code <adhoc|release> <file> <name>: item 9 for one code file.
check_code() {
	local mode=$1 file=$2 name=$3 info flags
	if ! codesign --verify --strict "$file" >/dev/null 2>&1; then
		fail "$name: not signed or not valid"
		return
	fi
	info=$(codesign -d --verbose=2 "$file" 2>&1)
	if ! flags=$(printf '%s\n' "$info" | flags_of); then
		fail "$name: no CodeDirectory flags in its signature"
		return
	fi
	if (((flags & 0x10000) == 0)); then
		fail "$name: no hardened runtime flag"
	fi
	if [ "$mode" = release ]; then
		if (((flags & 0x2) != 0)); then
			fail "$name: ad-hoc signature in a release"
		elif ! developer_id_signed "$info"; then
			fail "$name: not signed with a Developer ID and a timestamp"
		fi
	fi
}

check_app() {
	local mode=$1 app=$2 id=$3 version=$4 build=$5 got rel message
	bash "$PACKAGING_DIR/check-bundle.sh" "$app" "$id" "$version" >/dev/null ||
		fail "check-bundle.sh failed on the app (its lines are above)"
	got=$(plutil -extract CFBundleVersion raw -o - "$app/Contents/Info.plist" 2>/dev/null) || got=""
	[ "$got" = "$build" ] || fail "CFBundleVersion is '$got', not $build"
	codesign --verify --strict --deep "$app" >/dev/null 2>&1 ||
		fail "codesign --verify --strict --deep failed on the app"
	walk_bundle "$app"
	for message in ${REFUSED[@]+"${REFUSED[@]}"}; do
		fail "$message"
	done
	for rel in ${CODE_FILES[@]+"${CODE_FILES[@]}"}; do
		check_code "$mode" "$app/$rel" "$rel"
	done
	check_identifiers "$app" "$id"
	check_helper_team "$mode" "$app" "$version"
	check_bundled_openconnect "$app"
}

# The entitlements a code file is signed with, as compact JSON (`{}` for none).
entitlements_json() {
	local xml
	xml=$(codesign -d --entitlements - --xml "$1" 2>/dev/null) || xml=""
	if [ -z "$xml" ]; then
		echo '{}'
		return 0
	fi
	printf '%s' "$xml" | plutil -convert json -o - - 2>/dev/null || echo 'unreadable'
}

# The highest `minos` of any slice of <file> (`vtool -show-build`), or nothing.
minos_of() {
	vtool -show-build "$1" 2>/dev/null | awk '$1 == "minos" { print $2 }' | sort -t. -k1,1n -k2,2n | tail -n 1
}

release_archs() {
	case ${RELEASE_ARCH:-} in
	"") echo "arm64 x86_64" ;;
	arm64) echo arm64 ;;
	x86_64) echo x86_64 ;;
	*)
		echo "release_archs: RELEASE_ARCH=${RELEASE_ARCH} is not arm64 or x86_64" >&2
		return 2
		;;
	esac
}

release_triples() {
	local archs a out=""
	archs=$(release_archs) || return 2
	for a in $archs; do
		case $a in
		arm64) out="$out aarch64-apple-darwin" ;;
		x86_64) out="$out x86_64-apple-darwin" ;;
		*) return 2 ;;
		esac
	done
	echo "${out# }"
}

required_min_macos() {
	local tree=$1/Contents/Helpers/openconnect min=13.0 f m
	if [ -d "$tree" ] && [ ! -L "$tree" ]; then
		while IFS= read -r -d '' f; do
			while IFS= read -r m; do
				if ! printf '%s\n' "$m" | grep -Eq '^[0-9]+\.[0-9]+$'; then
					echo "required_min_macos: ${f#"$tree"/} has minos '$m'" >&2
					return 1
				fi
				if version_above "$m" "$min"; then min=$m; fi
			done < <(vtool -show-build "$f" 2>/dev/null | awk '$1 == "minos" { print $2 }')
		done < <(find "$tree" -type f -print0)
	fi
	echo "$min"
}

# 1 when version $1 (major.minor) is above $2.
version_above() {
	awk -v a="$1" -v b="$2" 'BEGIN { split(a, x, "."); split(b, y, "."); exit !((x[1] + 0 > y[1] + 0) || (x[1] + 0 == y[1] + 0 && x[2] + 0 > y[2] + 0)) }'
}

# check_bundled_openconnect <app>: item 15 (task 031). Contents/Helpers/openconnect holds
# bin/openconnect, etc/vpnc-script, etc/vpnc-wrapper and etc/gnutls-config (task 031.02); check_load_graph, check_imports and
# check_paths pass on it; bin/openconnect's entitlements are exactly {com.apple.security.cs.disable-library-validation:
# true} and no other file there has any; Contents/Resources/THIRD-PARTY.md has the `## Written
# offer` heading and a row for each file of the tree. A bundled file's minos above the app's
# LSMinimumSystemVersion fails (task 034). Warning, not failure: the bundled openconnect's archs
# differ from the Agent's (a universal bundle; with RELEASE_ARCH set check-bundle.sh fails it).
check_bundled_openconnect() {
	local app=$1 tree=$1/Contents/Helpers/openconnect notices=$1/Contents/Resources/THIRD-PARTY.md
	local rel f problems ents want oc_archs app_archs min m
	if [ ! -d "$tree" ] || [ -L "$tree" ]; then
		fail "15 bundled openconnect: Contents/Helpers/openconnect is missing"
		return
	fi
	for rel in bin/openconnect etc/vpnc-script etc/vpnc-wrapper etc/gnutls-config; do
		[ -f "$tree/$rel" ] && [ ! -L "$tree/$rel" ] || fail "15 bundled openconnect: $rel is missing"
	done
	if ! problems=$(check_load_graph "$tree"); then
		while IFS= read -r f; do fail "15 bundled openconnect: $f"; done <<<"$problems"
	fi
	if ! problems=$(check_imports "$tree" "$PACKAGING_DIR/bundled-imports.txt"); then
		while IFS= read -r f; do fail "15 bundled openconnect: $f"; done <<<"$problems"
	fi
	if ! problems=$(check_paths "$tree" "$PACKAGING_DIR/bundled-paths.txt"); then
		while IFS= read -r f; do fail "15 bundled openconnect: $f"; done <<<"$problems"
	fi
	want='{"com.apple.security.cs.disable-library-validation":true}'
	while IFS= read -r -d '' f; do
		rel=${f#"$tree"/}
		ents=$(entitlements_json "$f")
		if [ "$rel" = bin/openconnect ]; then
			[ "$ents" = "$want" ] || fail "15 bundled openconnect: bin/openconnect entitlements are $ents, not $want"
		else
			[ "$ents" = '{}' ] || fail "15 bundled openconnect: $rel has entitlements ($ents)"
		fi
	done < <(find "$tree" -type f -print0)
	if [ ! -f "$notices" ]; then
		fail "15 bundled openconnect: Contents/Resources/THIRD-PARTY.md is missing"
	else
		grep -qx '## Written offer' "$notices" || fail "15 bundled openconnect: THIRD-PARTY.md has no written offer"
		while IFS= read -r -d '' f; do
			rel=${f#"$tree"/}
			awk -F' [|] ' -v r="$rel" '$1 == "| " r { found = 1 } END { exit found ? 0 : 1 }' "$notices" ||
				fail "15 bundled openconnect: THIRD-PARTY.md has no row for $rel"
		done < <(find "$tree" -type f -print0)
	fi
	oc_archs=$(lipo -archs "$tree/bin/openconnect" 2>/dev/null | tr ' ' '\n' | sort | tr '\n' ' ')
	app_archs=$(lipo -archs "$app/Contents/MacOS/agent" 2>/dev/null | tr ' ' '\n' | sort | tr '\n' ' ')
	if [ "$oc_archs" != "$app_archs" ]; then
		echo "check-release: warning: bundled openconnect is ${oc_archs% }; the app is ${app_archs% }" >&2
	fi
	min=$(plutil -extract LSMinimumSystemVersion raw -o - "$app/Contents/Info.plist" 2>/dev/null) || min=13.0
	while IFS= read -r -d '' f; do
		m=$(minos_of "$f")
		[ -n "$m" ] || continue
		if version_above "$m" "$min"; then
			fail "15 bundled openconnect: ${f#"$tree"/} needs macOS $m; the app says $min"
		fi
	done < <(find "$tree" -type f -print0)
}

# Load commands a bundled Mach-O may carry after the rewrite (closed list, task 031).
BUNDLE_LOAD_CMDS="LC_SEGMENT_64 LC_DYLD_INFO LC_DYLD_INFO_ONLY LC_DYLD_CHAINED_FIXUPS LC_DYLD_EXPORTS_TRIE LC_SYMTAB LC_DYSYMTAB LC_LOAD_DYLINKER LC_UUID LC_BUILD_VERSION LC_VERSION_MIN_MACOSX LC_SOURCE_VERSION LC_MAIN LC_LOAD_DYLIB LC_LOAD_WEAK_DYLIB LC_REEXPORT_DYLIB LC_ID_DYLIB LC_FUNCTION_STARTS LC_DATA_IN_CODE LC_CODE_SIGNATURE LC_ENCRYPTION_INFO_64 LC_LINKER_OPTIMIZATION_HINT LC_ATOM_INFO LC_NOTE"
# Runtime loaders and the exec family (closed lists, task 031 D9).
LOADER_SYMBOLS="_dlopen _dlopen_from _dlopen_preflight _dlopen_audited _NSAddImage _NSLinkModule _NSCreateObjectFileImageFromFile _NSCreateObjectFileImageFromMemory _CFBundleLoadExecutable _CFBundleLoadExecutableAndReturnError"
EXEC_SYMBOLS="_execve _execv _execvp _execvP _execl _execlp _execle _execvpe _posix_spawn _posix_spawnp _system _popen _fork _vfork"

macho_commands() {
	otool -arch all -l "$1" 2>/dev/null | awk '
		/^Load command [0-9]+$/ { if (n) print cmd "\t" val; n = 1; cmd = ""; val = ""; next }
		n && $1 == "cmd" { cmd = $2; next }
		n && ($1 == "name" || $1 == "path") && cmd ~ /(DYLIB|RPATH|DYLINKER)$/ {
			v = $0; sub(/^ *(name|path) /, "", v); sub(/ \(offset [0-9]+\)$/, "", v); val = v
		}
		END { if (n) print cmd "\t" val }'
}

# Prefixes on the sealed system volume a bundled Mach-O may name as "system" (closed list, task 031
# round 3): no firmlink (/usr/share/firmlinks) and no user-writable directory is under either; two kinds of
# symlink lead off the system volume: /usr/lib/cron → /private/var/at (root and daemon owned) and some
# /System/Library/Frameworks/*.framework → /System/Volumes/Preboot/Cryptexes/OS (sealed cryptex).
SEALED_PREFIXES="/usr/lib/ /System/Library/Frameworks/"
# The one definition of system_path, as an awk function (used by system_path for load commands and
# by path_classify for path strings): `sealed(p)` is 1 when p starts with one of SEALED_PREFIXES
# (variable `prefixes`) and has more after it, has no trailing `/`, and every component is
# [A-Za-z0-9._+-]+ and not `.` or `..`; 0 for anything else. Run with LC_ALL=C.
SEALED_AWK='
function sealed(p,   n, i, part, pre, ok) {
	ok = 0
	n = split(prefixes, pre, " ")
	for (i = 1; i <= n; i++) if (index(p, pre[i]) == 1 && length(p) > length(pre[i])) ok = 1
	if (!ok || substr(p, length(p)) == "/") return 0
	n = split(substr(p, 2), part, "/")
	for (i = 1; i <= n; i++) {
		if (part[i] == "" || part[i] == "." || part[i] == "..") return 0
		if (part[i] !~ /^[A-Za-z0-9._+-]+$/) return 0
	}
	return 1
}'

system_path() {
	OCUI_P=$1 LC_ALL=C awk -v prefixes="$SEALED_PREFIXES" "$SEALED_AWK"'
		BEGIN { exit sealed(ENVIRON["OCUI_P"]) ? 0 : 1 }'
}

lib_name_ok() {
	[[ $1 =~ ^[A-Za-z0-9][A-Za-z0-9._+-]{0,127}$ ]] && [[ $1 == *.dylib ]]
}

check_load_graph() {
	local tree=$1 f rel name prefix cmd val bad=0
	for f in "$tree/bin/openconnect" "$tree"/lib/*; do
		[ -e "$f" ] || [ -L "$f" ] || continue
		rel=${f#"$tree"/}
		name=${f##*/}
		if [ -L "$f" ] || [ ! -f "$f" ]; then
			echo "$rel: not a regular file"
			bad=1
			continue
		fi
		if ! otool -arch all -l "$f" >/dev/null 2>&1 || ! lipo -archs "$f" >/dev/null 2>&1; then
			echo "$rel: not a Mach-O"
			bad=1
			continue
		fi
		case $rel in
		bin/*) prefix='@loader_path/../lib/' ;;
		*)
			prefix='@loader_path/'
			lib_name_ok "$name" || { echo "$rel: not a dylib name"; bad=1; }
			;;
		esac
		while IFS=$'\t' read -r cmd val; do
			case " $BUNDLE_LOAD_CMDS " in
			*" $cmd "*) ;;
			*)
				echo "$rel: load command $cmd is not allowed"
				bad=1
				continue
				;;
			esac
			case $cmd in
			LC_LOAD_DYLIB | LC_LOAD_WEAK_DYLIB | LC_REEXPORT_DYLIB)
				if system_path "$val"; then
					:
				elif [[ $val == "$prefix"* ]] && lib_name_ok "${val#"$prefix"}" && [ -f "$tree/lib/${val#"$prefix"}" ]; then
					:
				else
					echo "$rel: loads $val (outside the bundle)"
					bad=1
				fi
				;;
			LC_ID_DYLIB)
				if [ "$rel" = bin/openconnect ] || [ "$val" != "@loader_path/$name" ]; then
					echo "$rel: install name $val is not @loader_path/$name"
					bad=1
				fi
				;;
			LC_LOAD_DYLINKER)
				[ "$val" = /usr/lib/dyld ] || { echo "$rel: dylinker $val is not /usr/lib/dyld"; bad=1; }
				;;
			esac
		done < <(macho_commands "$f")
	done
	return $bad
}

allowed_import() {
	awk -F'\t' -v f="$2" -v s="$3" '$1 !~ /^#/ && $1 == f && $2 == s { found = 1 } END { exit found ? 0 : 1 }' "$1"
}

check_imports() {
	local tree=$1 allow=$2 f name sym base bad=0
	for f in "$tree/bin/openconnect" "$tree"/lib/*; do
		[ -f "$f" ] && [ ! -L "$f" ] || continue
		name=${f##*/}
		while IFS= read -r sym; do
			base=${sym%%\$*}
			case " $LOADER_SYMBOLS $EXEC_SYMBOLS " in *" $base "*) ;; *) continue ;; esac
			if ! allowed_import "$allow" "$name" "$base"; then
				echo "${f#"$tree"/}: imports $sym (not in bundled-imports.txt)"
				bad=1
			fi
		done < <(nm -u -arch all "$f" 2>/dev/null | awk 'NF == 1 && $1 !~ /:$/ { print $1 }')
	done
	return $bad
}

# Compiled-in paths (task 031 rounds 2-4, G9). NEUTRAL_PATH is on the sealed system volume: it
# does not exist and nobody, root included, can create it. PATHS_BREW is the bundle step's Homebrew
# prefix (empty in check-release); a `<brew>` template token stands for /opt/homebrew, /usr/local
# or PATHS_BREW.
NEUTRAL_PATH=/System/ocui-none
PATHS_BREW=${PATHS_BREW-}

# The code sections the path scan does not read (closed list, task 034.01): `<segment>,<section>`.
# The instruction bytes of the bundled bottles lie in these (034.01-log-plan.md R6s, R7, R8:
# __TEXT,__text, and once __TEXT,__stubs); __TEXT,__stub_helper is the linker's third code section.
CODE_SECTIONS="__TEXT,__text __TEXT,__stubs __TEXT,__stub_helper"

# macho_sections <thin Mach-O>: `<file offset> <size>` per section that holds file bytes (every
# section of every segment but the zerofill types 1, 12, 18, those of size 0, and a
# CODE_SECTIONS section whose flags have S_ATTR_PURE_INSTRUCTIONS (0x80000000) or
# S_ATTR_SOME_INSTRUCTIONS (0x400), task 034.01: a section matching only one of the two is read).
# MACHO_SECTIONS_AWK reads the `otool -l` listing (task 034.01 round 2): each `Section` block must
# be its nine lines `sectname`, `segname`, `addr`, `size`, `offset`, `align`, `reloff`, `nreloc`,
# `flags` in that order, each with otool's exact key prefix; the section and segment names are the
# whole rest of their lines (spaces, tabs and otool's `(does not match segment)` note included);
# size and flags are hex, offset decimal. A section is on CODE_SECTIONS only when both names equal
# an entry's two halves exactly. A block off that grammar (a name holding a newline, a missing or
# reordered line, a malformed number, the listing ending inside a block), an otool failure, a
# listing with no `Section` block (task 034.02), a section of size above 0 at offset 0 that is not
# a zerofill type (task 034.02 round 2), or a section whose bytes lie past the end of the file →
# one line `0 <file size>`: the whole file is read.
MACHO_SECTIONS_AWK='
	BEGIN {
		n = split(code, cl, " ")
		for (i = 1; i <= n; i++) {
			k = index(cl[i], ",")
			cs[i] = substr(cl[i], 1, k - 1)
			cn[i] = substr(cl[i], k + 1)
		}
		split("  sectname |   segname |      addr |      size |    offset |     align |    reloff |    nreloc |     flags ", key, "|")
	}
	s == 0 && $0 == "Section" { s = 1; next }
	s >= 1 {
		p = key[s]
		if (substr($0, 1, length(p)) != p) { bad = 1; exit 1 }
		v = substr($0, length(p) + 1)
		if (s == 1) sect = v
		else if (s == 2) seg = v
		else if (s == 4) { z = v; if (z !~ /^0x[0-9a-fA-F]+$/ || length(z) > 18) { bad = 1; exit 1 } }
		else if (s == 5) { o = v; if (o !~ /^[0-9]+$/ || length(o) > 10) { bad = 1; exit 1 } }
		else if (s == 9) { fl = v; if (fl !~ /^0x[0-9a-fA-F]+$/ || length(fl) > 10) { bad = 1; exit 1 } }
		if (s < 9) { s++; next }
		m = 0
		for (i = 1; i <= n; i++) if (seg == cs[i] && sect == cn[i]) m = 1
		out[++no] = o " " z " " fl " " m
		s = 0
	}
	END {
		if (bad || s) exit 1
		for (i = 1; i <= no; i++) print out[i]
	}'
macho_sections() {
	local f=$1 listing size o z fl m t
	size=$(($(wc -c <"$f")))
	if ! listing=$(
		otool -l "$f" 2>/dev/null | LC_ALL=C awk -v code="$CODE_SECTIONS" "$MACHO_SECTIONS_AWK"
		st=("${PIPESTATUS[@]}")
		[ "${st[0]}" -eq 0 ] && [ "${st[1]}" -eq 0 ]
	) || [ -z "$listing" ]; then
		echo "0 $size"
		return 0
	fi
	local -a rows=()
	while read -r o z fl m; do
		[ -n "$o" ] || continue
		t=$((fl & 0xff))
		case $t in 1 | 12 | 18) continue ;; esac
		if ((z < 0 || o + z > size)); then
			echo "0 $size"
			return 0
		fi
		if ((z == 0)); then continue; fi
		if ((o == 0)); then
			echo "0 $size"
			return 0
		fi
		if (((fl & 0x80000400) != 0)) && [ "$m" = 1 ]; then continue; fi
		rows+=("$o $((z))")
	done <<<"$listing"
	[ "${#rows[@]}" -eq 0 ] || printf '%s\n' "${rows[@]}"
}

# path_strings <thin Mach-O>: `<file offset><TAB><run>` per path string: each section of
# macho_sections is split at every byte outside printable ASCII (0x20-0x7e), so each run is
# printable; every run that contains a `/` (anywhere: a `/` starts an absolute path wherever it is)
# is a path string. The listed code sections are not read (macho_sections, CODE_SECTIONS). A
# section whose pipeline fails (any command but `tail` exiting non-zero; `tail` may also end on
# SIGPIPE, status 141, once `head` has its bytes) prints `-<TAB><unreadable section <offset>>`
# instead of its runs (task 034.02). A file that is not a thin Mach-O (macho_kind) prints
# `-<TAB><not a thin Mach-O>` and nothing else: its section offsets would not be file offsets
# (task 034.02 round 2).
path_strings() {
	local f=$1 o z out
	if [ "$(macho_kind "$f")" != thin ]; then
		printf -- '-\t<not a thin Mach-O>\n'
		return 0
	fi
	while read -r o z; do
		if ! out=$(
			tail -c +$((o + 1)) "$f" | head -c "$z" | LC_ALL=C tr -c ' -~' '\n' |
				LC_ALL=C awk -v base="$o" '
					{ off = base + pos; pos += length($0) + 1 }
					index($0, "/") { printf "%d\t%s\n", off, $0 }'
			st=("${PIPESTATUS[@]}")
			{ [ "${st[0]}" -eq 0 ] || [ "${st[0]}" -eq 141 ]; } && [ "${st[1]}" -eq 0 ] &&
				[ "${st[2]}" -eq 0 ] && [ "${st[3]}" -eq 0 ]
		); then
			printf -- '-\t<unreadable section %s>\n' "$o"
			continue
		fi
		[ -z "$out" ] || printf '%s\n' "$out"
	done < <(macho_sections "$f")
}

# macho_kind <file>: the file's first four bytes as one of (closed list, task 034.02 round 2):
#   thin   a thin Mach-O (fe ed fa ce, fe ed fa cf, ce fa ed fe, cf fa ed fe): otool -l gives file
#          offsets;
#   fat    a universal file (ca fe ba be, ca fe ba bf: fat32, fat64), any slice count;
#   other  anything else, an unreadable file and a file shorter than four bytes included.
macho_kind() {
	local m
	m=$(od -An -tx1 -N4 "$1" 2>/dev/null)
	case ${m//[[:space:]]/} in
	feedface | feedfacf | cefaedfe | cffaedfe) echo thin ;;
	cafebabe | cafebabf) echo fat ;;
	*) echo other ;;
	esac
}

# file_path_strings <Mach-O>: path_strings of the file's bytes as otool describes them, by
# macho_kind (task 034.02 round 2): thin → path_strings of the file; fat → every slice is thinned
# into a temp directory first, one-slice files included (the offsets are then the slice's); other
# → `-<TAB><unreadable file>`. A fat file whose `lipo -archs` fails, or does not name exactly as
# many distinct archs as the header's nfat_arch, prints `-<TAB><unreadable file>`; a slice lipo
# cannot thin prints `-<TAB><unreadable slice <arch>>` (task 034.02); path_classify gives every `-`
# line the kind none.
file_path_strings() {
	local f=$1 archs a tmp n counts
	case $(macho_kind "$f") in
	thin) path_strings "$f" ;;
	fat)
		n=$(od -An -tu1 -j4 -N4 "$f" 2>/dev/null |
			awk 'NF == 4 { print (($1 * 256 + $2) * 256 + $3) * 256 + $4 }')
		if ! archs=$(lipo -archs "$f" 2>/dev/null); then
			printf -- '-\t<unreadable file>\n'
			return 0
		fi
		counts=$(printf '%s\n' "$archs" |
			awk '{ for (i = 1; i <= NF; i++) { t++; if (!seen[$i]++) u++ } } END { print t + 0, u + 0 }')
		if [ -z "$n" ] || [ "$n" -eq 0 ] || [ "$counts" != "$n $n" ]; then
			printf -- '-\t<unreadable file>\n'
			return 0
		fi
		tmp=$(/usr/bin/mktemp -d "${TMPDIR:-/tmp}/ocui-paths.XXXXXX")
		for a in $archs; do
			if lipo -thin "$a" -output "$tmp/$a" "$f" 2>/dev/null; then
				path_strings "$tmp/$a"
			else
				printf -- '-\t<unreadable slice %s>\n' "$a"
			fi
		done
		rm -rf -- "$tmp"
		;;
	*) printf -- '-\t<unreadable file>\n' ;;
	esac
}

# Entries of / on a stock macOS (closed list, task 034.02): `ls -a /` and the top-level names of
# /usr/share/firmlinks on macOS 26.5.2, compared in lower case. Known limit: a root entry another
# macOS version or synthetic.conf adds is not on it (test root_entries_cover_this_hosts_root checks
# the root of every host the tests run on).
ROOT_ENTRIES=".VolumeIcon.icns .file .nofollow .resolve .vol AppleInternal Applications Library System Users Volumes bin cores dev etc home opt pkg private sbin tmp usr var"
# PLAIN_AWK (task 034.02): plain_init() reads ENVIRON OCUI_ROOTS (ROOT_ENTRIES) and OCUI_BREW
# (PATHS_BREW) and returns the number of root names (0: the caller refuses). plain(s) is 1 when s
# holds none of /usr/local, /opt/homebrew and PATHS_BREW (lower-cased, as substrings) and each word
# of s (split at every byte outside [A-Za-z0-9._+@/-]) passes T (no `/` whose preceding text in the
# word ends, lower-cased, with a ROOT_ENTRIES name, and, for a word holding a `/`, the whole word
# does not end with one either: `abc/tmp`, task 034.02 round 2) and is W0 (no `/`), W1 (`/` and no name), W2
# (one name after `/`, not a ROOT_ENTRIES name) or W3 (relative, its first name past `.` / `..` not
# one); 0 for anything else. Run with LC_ALL=C.
PLAIN_AWK='
function plain_init(   n, i, r) {
	n = split(tolower(ENVIRON["OCUI_ROOTS"]), r, " ")
	for (i = 1; i <= n; i++) root[r[i]] = 1
	np = split("/usr/local /opt/homebrew", pre, " ")
	if (ENVIRON["OCUI_BREW"] != "") pre[++np] = tolower(ENVIRON["OCUI_BREW"])
	return n
}
function plain(s,   l, i, nw, w, j, m, k, seg, ne, first, x, before, r) {
	l = tolower(s)
	for (i = 1; i <= np; i++) if (index(l, pre[i]) > 0) return 0
	nw = split(s, w, "[^A-Za-z0-9._+@/-]+")
	for (i = 1; i <= nw; i++) {
		if (index(w[i], "/") == 0) continue
		m = length(w[i])
		for (j = 1; j <= m + 1; j++) {
			if (j <= m && substr(w[i], j, 1) != "/") continue
			before = tolower(substr(w[i], 1, j - 1))
			for (r in root)
				if (length(before) >= length(r) && substr(before, length(before) - length(r) + 1) == r) return 0
		}
		k = split(w[i], seg, "/")
		if (substr(w[i], 1, 1) == "/") {
			ne = 0
			first = ""
			for (x = 1; x <= k; x++) if (seg[x] != "") { ne++; if (ne == 1) first = seg[x] }
			if (ne == 0) continue
			if (ne == 1 && !(tolower(first) in root)) continue
			return 0
		}
		first = ""
		for (x = 1; x <= k; x++) if (seg[x] != "" && seg[x] != "." && seg[x] != "..") { first = seg[x]; break }
		if (first == "" || !(tolower(first) in root)) continue
		return 0
	}
	return 1
}'

# path_candidate <string>: exit 0 when PLAIN_AWK's plain() refuses <string> (the check would report
# it without a row), 1 when it is plain, 2 when ROOT_ENTRIES is empty.
path_candidate() {
	OCUI_P=$1 OCUI_BREW=$PATHS_BREW OCUI_ROOTS=$ROOT_ENTRIES LC_ALL=C awk "$PLAIN_AWK"'
		BEGIN { if (plain_init() == 0) exit 2; exit plain(ENVIRON["OCUI_P"]) ? 1 : 0 }'
}

# path_classify <list> <file name>: reads `<offset><TAB><string>` lines (file_path_strings) and
# prints `<offset><TAB><kind><TAB><string>` for each, <kind> being (closed list, first that holds):
#   none    the offset is `-` (an unreadable file, slice or section; task 034.02);
#   sealed  the whole string is NEUTRAL_PATH or a system_path (SEALED_AWK);
#   patch / keep  the kind of the first row of <list> (packaging/bundled-paths.txt:
#           `<file name><TAB><kind><TAB><template><TAB><why>`, `#` lines skipped) for <file name>
#           whose template matches the whole string; a row of a kind other than patch or keep
#           matches nothing; a row whose <why> starts `P6 ` is matched literally (its template is
#           the string itself, `<brew>` and `<v>` included). A template matches when it equals the string with `<brew>` replaced by
#           /opt/homebrew, /usr/local or PATHS_BREW and its first `<v>` (if any) by one component
#           [A-Za-z0-9][A-Za-z0-9._+-]*;
#   plain   PLAIN_AWK's plain(): no install prefix and every word passing T and one of W0-W3
#           (task 034.02);
#   none    anything else. With ROOT_ENTRIES empty it exits 2 before reading a line.
path_classify() {
	OCUI_BREW=$PATHS_BREW OCUI_ROOTS=$ROOT_ENTRIES LC_ALL=C awk -F'\t' -v list="$1" -v name="$2" \
		-v neutral="$NEUTRAL_PATH" -v prefixes="$SEALED_PREFIXES" "$SEALED_AWK$PLAIN_AWK"'
		function lit(t, a, b,   out, k) {
			out = ""
			while ((k = index(t, a)) > 0) { out = out substr(t, 1, k - 1) b; t = substr(t, k + length(a)) }
			return out t
		}
		function tmatch(t, s,   nb, bs, i, e, k, pre, suf, mid) {
			nb = split("/opt/homebrew /usr/local" (brew != "" ? " " brew : ""), bs, " ")
			for (i = 1; i <= nb; i++) {
				e = lit(t, "<brew>", bs[i])
				if ((k = index(e, "<v>")) == 0) { if (s == e) return 1; continue }
				pre = substr(e, 1, k - 1); suf = substr(e, k + 3)
				if (length(s) <= length(pre) + length(suf)) continue
				if (substr(s, 1, length(pre)) != pre) continue
				if (substr(s, length(s) - length(suf) + 1) != suf) continue
				mid = substr(s, length(pre) + 1, length(s) - length(pre) - length(suf))
				if (mid ~ /^[A-Za-z0-9][A-Za-z0-9._+-]*$/) return 1
			}
			return 0
		}
		BEGIN {
			if (plain_init() == 0) exit 2
			brew = ENVIRON["OCUI_BREW"]
			while ((getline line < list) > 0) {
				if (line == "" || substr(line, 1, 1) == "#") continue
				split(line, c, "\t")
				if (c[1] != name || (c[2] != "patch" && c[2] != "keep")) continue
				n++
				if (substr(c[4], 1, 3) != "P6 " && (index(c[3], "<brew>") || index(c[3], "<v>"))) { tk[++nt] = c[2]; tt[nt] = c[3]; ti[nt] = n }
				else if (!(c[3] in ek)) { ek[c[3]] = c[2]; ei[c[3]] = n }
			}
			close(list)
		}
		{
			off = $1; s = substr($0, length($1) + 2)
			if (off == "-") { print off "\tnone\t" s; next }
			if (s == neutral || sealed(s)) { print off "\tsealed\t" s; next }
			best = 0; kind = "none"
			if (s in ek) { best = ei[s]; kind = ek[s] }
			for (i = 1; i <= nt; i++) {
				if (best && ti[i] > best) break
				if (tmatch(tt[i], s)) { kind = tk[i]; break }
			}
			if (kind == "none" && plain(s)) kind = "plain"
			print off "\t" kind "\t" s
		}'
}

# classified_paths <file> <list>: path_classify of file_path_strings <file> (task 034.02, fail
# closed): prints the classified lines and returns 0 only when path_classify exits 0 and prints
# exactly one line per run; returns 1 otherwise (nothing to trust).
classified_paths() {
	local f=$1 list=$2 runs out n m
	runs=$(file_path_strings "$f")
	if [ -z "$runs" ]; then n=0; else n=$(($(printf '%s\n' "$runs" | wc -l))); fi
	if [ "$n" -eq 0 ]; then
		out=$(path_classify "$list" "${f##*/}" </dev/null) || return 1
	else
		out=$(printf '%s\n' "$runs" | path_classify "$list" "${f##*/}") || return 1
	fi
	if [ -z "$out" ]; then m=0; else m=$(($(printf '%s\n' "$out" | wc -l))); fi
	[ "$n" -eq "$m" ] || return 1
	[ "$m" -eq 0 ] || printf '%s\n' "$out"
}

# patch_paths <file> <rel> <list>: overwrites in place each path string of <file> that
# path_classify gives the kind `patch` with NEUTRAL_PATH and NUL bytes up to the string's length
# (the bytes at the offset are re-read first and must equal the string). Prints one line per
# problem and returns 1: classified_paths failing (`<rel>: path check failed`, task 034.02; nothing
# is changed), a file holding such a string whose macho_kind is not thin (`cannot patch a
# universal file` for fat, task 034.02 round 2), a string shorter than NEUTRAL_PATH, bytes
# that differ. Nothing is changed for a file without a match.
patch_paths() {
	local f=$1 rel=$2 list=$3 off s kind got i classified
	local -a offs=() strs=()
	if ! classified=$(classified_paths "$f" "$list"); then
		echo "$rel: path check failed"
		return 1
	fi
	while IFS=$'\t' read -r off kind s; do
		[ "$kind" = patch ] || continue
		offs+=("$off")
		strs+=("$s")
	done <<<"$classified"
	[ "${#offs[@]}" -gt 0 ] || return 0
	case $(macho_kind "$f") in
	thin) ;;
	fat)
		echo "$rel: cannot patch a universal file"
		return 1
		;;
	*)
		echo "$rel: cannot patch a file that is not a thin Mach-O"
		return 1
		;;
	esac
	for ((i = 0; i < ${#offs[@]}; i++)); do
		off=${offs[$i]}
		s=${strs[$i]}
		if [ "${#s}" -lt "${#NEUTRAL_PATH}" ]; then
			echo "$rel: $s is shorter than $NEUTRAL_PATH"
			return 1
		fi
		got=$(tail -c +$((off + 1)) "$f" | head -c "${#s}")
		if [ "$got" != "$s" ]; then
			echo "$rel: bytes at $off are not $s"
			return 1
		fi
		{
			printf '%s' "$NEUTRAL_PATH"
			head -c $((${#s} - ${#NEUTRAL_PATH})) /dev/zero
		} | dd of="$f" bs=1 seek="$off" conv=notrunc 2>/dev/null || {
			echo "$rel: writing at $off failed"
			return 1
		}
	done
	return 0
}

# check_paths <tree> <list>: prints one line per path string of a bundled Mach-O (bin/openconnect,
# lib/*) by its path_classify kind: sealed, keep or plain → nothing; patch → `<rel>: compiled-in
# path <s> is not neutralised`; any other kind → `<rel>: compiled-in path <s> is not in
# bundled-paths.txt`; classified_paths failing → `<rel>: path check failed` (task 034.02). Returns
# 1 when it printed any.
check_paths() {
	local tree=$1 list=$2 f rel off s kind bad=0 classified
	for f in "$tree/bin/openconnect" "$tree"/lib/*; do
		[ -f "$f" ] && [ ! -L "$f" ] || continue
		rel=${f#"$tree"/}
		if ! classified=$(classified_paths "$f" "$list"); then
			echo "$rel: path check failed"
			bad=1
			continue
		fi
		[ -n "$classified" ] || continue
		while IFS=$'\t' read -r off kind s; do
			case $kind in
			sealed | keep | plain) continue ;;
			patch) echo "$rel: compiled-in path $s is not neutralised" ;;
			*) echo "$rel: compiled-in path $s is not in bundled-paths.txt" ;;
			esac
			bad=1
		done <<<"$classified"
	done
	return $bad
}
