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
# check_app <adhoc|release> <app> <bundle id> <version> <build>
#                     the app items of check-release.sh (6–9), each failure through the caller's
#                     `fail <message>`.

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
}
