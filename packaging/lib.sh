# shellcheck shell=bash
# Shared by sign.sh, dmg.sh and check-release.sh (sourced, never run). Written for bash 3.2.
#
# code_kind <file>   prints the kind of a regular file (closed list, first match wins):
#                      macho    `lipo -archs` reads it (the rule check-bundle.sh uses)
#                      script   its first two bytes are `#!`
#                      data     no execute bit (user, group or other)
#                      unknown  anything else: an executable that is neither of the first two
# walk_bundle <app>  classifies every entry under <app> (find, not following symlinks) into
#                    CODE_FILES (relative paths of macho and script files) and REFUSED (one
#                    message per entry outside the closed list):
#                      a directory named Contents, or below it with no `.` in its name or ending
#                      in .lproj → walked; any other directory → refused (nested bundle or
#                      unknown directory kind); a symlink → left to the app's seal; a regular
#                      file → by code_kind (unknown → refused); anything else (fifo, socket,
#                      device) → refused; any entry in the app root other than Contents → refused.
# flags_of            reads `codesign -d --verbose=2` output on stdin and prints the CodeDirectory
#                     flags (`0x…`); exit 1 when there is no such field.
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
# system_path <path>  exit 0 when <path> is absolute, under /usr/lib/ or /System/, with no empty,
#                     `.` or `..` component (so no `//`) and no trailing `/`.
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
			data) ;;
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
	awk '$1 == "CodeDirectory" {
		for (i = 2; i <= NF; i++) if ($i ~ /^flags=0x[0-9a-fA-F]+/) {
			v = $i; sub(/^flags=/, "", v); sub(/\(.*$/, "", v); print v; found = 1; exit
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

# 1 when version $1 (major.minor) is above $2.
version_above() {
	awk -v a="$1" -v b="$2" 'BEGIN { split(a, x, "."); split(b, y, "."); exit !((x[1] + 0 > y[1] + 0) || (x[1] + 0 == y[1] + 0 && x[2] + 0 > y[2] + 0)) }'
}

# check_bundled_openconnect <app>: item 15 (task 031). Contents/Helpers/openconnect holds
# bin/openconnect, etc/vpnc-script and etc/vpnc-wrapper; check_load_graph and check_imports pass on
# it; bin/openconnect's entitlements are exactly {com.apple.security.cs.disable-library-validation:
# true} and no other file there has any; Contents/Resources/THIRD-PARTY.md has the `## Written
# offer` heading and a row for each file of the tree. Warnings only (stderr, not failures): the
# bundled openconnect's archs differ from the Agent's; a bundled file's minos is above the app's
# LSMinimumSystemVersion.
check_bundled_openconnect() {
	local app=$1 tree=$1/Contents/Helpers/openconnect notices=$1/Contents/Resources/THIRD-PARTY.md
	local rel f problems ents want oc_archs app_archs min m
	if [ ! -d "$tree" ] || [ -L "$tree" ]; then
		fail "15 bundled openconnect: Contents/Helpers/openconnect is missing"
		return
	fi
	for rel in bin/openconnect etc/vpnc-script etc/vpnc-wrapper; do
		[ -f "$tree/$rel" ] && [ ! -L "$tree/$rel" ] || fail "15 bundled openconnect: $rel is missing"
	done
	if ! problems=$(check_load_graph "$tree"); then
		while IFS= read -r f; do fail "15 bundled openconnect: $f"; done <<<"$problems"
	fi
	if ! problems=$(check_imports "$tree" "$PACKAGING_DIR/bundled-imports.txt"); then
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
			echo "check-release: warning: ${f#"$tree"/} needs macOS $m; the app says $min" >&2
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

system_path() {
	local p=$1 part
	case $p in /usr/lib/* | /System/*) ;; *) return 1 ;; esac
	case $p in */) return 1 ;; esac
	local -a parts
	IFS=/ read -r -a parts <<<"${p#/}"
	for part in "${parts[@]}"; do
		case $part in "" | . | ..) return 1 ;; esac
	done
	return 0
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
