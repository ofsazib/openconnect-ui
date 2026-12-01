#!/usr/bin/env bash
# Gives a linked git worktree its own Docker stack and shared run state, so independent tasks can
# run side by side (.claude/PARALLEL.md, skill `parallel-tasks`). Run it from anywhere in the
# worktree, before any `make` target: `bash scripts/worktree-env.sh`. Safe to rerun.
#
# The components come from .claude/project.json (read by scripts/lib/worktree.mjs; needs node).
# Each component whose kind is neither `infra` nor `desktop` gets a stack; per such component, at <path>:
# - <path>/<env_file> (default `.env`; created from <env_file>.example if missing): a block under
#   one marker with this worktree's host ports (every component's `ports` keys, so one component
#   can reach another's), and, in the first such component's file only, COMPOSE_PROJECT_NAME.
#   Every other line is kept.
# - <path>/.worktree.local (git-ignored, read by the component's Makefile with `-include`):
#     IMAGE := <compose project>-<suffix>        LIVE := <compose project>-<suffix>-tools
#     TEST_WORKERS ?= <n>                        this worktree's share of the host's cores:
#   reserve = 3 when cores >= 8, 2 when cores are 5-7, 0 when cores <= 4; usable = cores - reserve;
#   n = max(1, usable / live worktrees). Cores come from HOST_CORES, else `getconf
#   _NPROCESSORS_ONLN`; a value that is not a whole number counts as 1 core. A run rewrites that
#   line in every live worktree's files, so a new worktree lowers the others' share.
# - a `desktop` component runs no stack: it gets only <path>/.worktree.local with its TEST_WORKERS
#   line (below). When no component runs a stack, there is no compose project, port or name at all.
# - a component listing a `worktree-init` target: `make -s -C <path> worktree-init` once per run
#   (e.g. fetch a test-selection cache when missing); a failure is only a warning.
# - .claude/state: a symlink to the main checkout's, so run state (the usage hold) is shared.
#   The run level is not in it: it is each checkout's own git-ignored `.run-level`, so one task
#   ending never clears another's, and no write resolves outside the worktree.
#
# Names: the compose project is <slug>-<folder>-<6 hex> (<folder>-<6 hex> when the folder already
# starts with <slug>-), <6 hex> being the start of the SHA-256 of the worktree's physical path. The
# same path always gets the same names; two worktrees with one folder name never share one (a hash
# collision between live worktrees is refused).
#
# Ports come from a slot N (1-99) kept in the repository's shared git dir: component number c
# (its place in project.json, from 0) gets 20000 + N*100 + c*10 + k for its k-th port key. Slots of
# removed worktrees are freed on the next run; a worktree keeps its slot on a rerun.
#
# Three read-only modes write nothing. Each finds the worktree from git's own listing (`git
# worktree list --porcelain` of the caller's repository), never from the path string: the given
# path (default: the current folder, which must then be the worktree's root) has to be exactly a
# root git lists, compared by physical path. A symlink as the last part of the path, a folder git
# doesn't list, the main checkout, and a physical folder git lists for two worktrees are refused.
# - `--worktree <path>` prints that worktree's physical root.
# - `--removable <path>` prints it too, but also refuses a worktree git lists as `locked`, one
#   with another listed worktree inside it, and one holding any `.git` other than its own.
# - `--names [<path>]` prints its Docker names as KEY=value lines (COMPOSE_PROJECT_NAME, then
#   IMAGE_<suffix> and TOOLS_<suffix> per component), derived from the checked root, only after
#   checking the shell entered that root and the worktree's files hold exactly those names. When
#   no component runs a Docker stack it prints nothing and exits 0 (after the same worktree checks):
#   there is nothing Docker-side to remove.
# A refusal exits 1 with the reason on stderr and nothing on stdout.
#
# In the main checkout setup does nothing (the defaults stay: compose project <slug>, images
# <slug>-<suffix>, tools containers <folder>-<suffix>-tools). `--names` refuses there.
set -euo pipefail

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
LIB="$SCRIPT_DIR/lib/worktree.mjs"

usage() {
	echo "usage: bash scripts/worktree-env.sh [--names [<worktree>] | --worktree <worktree> | --removable <worktree>]" >&2
	exit 2
}

refuse() {
	echo "worktree-env: $1" >&2
	exit 1
}

# Prints the physical root of the worktree that `git worktree list --porcelain` lists at path $1,
# or refuses. With $2 = removable it also refuses a locked worktree and one with another inside.
resolve_worktree() {
	local given=$1 removable=${2:-} base parent phys line path="" entry_phys main_phys="" matches=0
	local locked="" lock_reason="" nested="" current=0
	while [ "$given" != / ] && [ "${given%/}" != "$given" ]; do given=${given%/}; done
	[ -n "$given" ] || refuse "an empty path names no worktree"
	[ ! -L "$given" ] || refuse "$given is a symlink, not a worktree folder: nothing is resolved through it"
	[ -d "$given" ] || refuse "$given is not a folder"
	phys=$(cd -- "$given" && pwd -P) || refuse "$given can't be entered"
	git rev-parse --git-dir >/dev/null 2>&1 || refuse "$(pwd) is not inside a git checkout, so there is no worktree list to check $given against"
	while IFS= read -r -d '' line; do
		case "$line" in
		"worktree "*)
			path=${line#worktree }
			entry_phys=$(cd -- "$path" 2>/dev/null && pwd -P) || entry_phys=$path
			[ -n "$main_phys" ] || main_phys=$entry_phys
			current=0
			if [ "$entry_phys" = "$phys" ]; then
				matches=$((matches + 1))
				current=1
			else
				case "$entry_phys/" in "$phys"/*) nested=${nested:-$path} ;; esac
				case "$path/" in "$phys"/*) nested=${nested:-$path} ;; esac
			fi
			;;
		locked) [ "$current" = 0 ] || { locked=1; lock_reason="no reason given"; } ;;
		"locked "*) [ "$current" = 0 ] || { locked=1; lock_reason=${line#locked }; } ;;
		esac
	done < <(git worktree list --porcelain -z)
	[ "$phys" != "$main_phys" ] || refuse "$given is the main checkout: it has no worktree names, and its stack is never removed"
	base=$(basename -- "$given")
	case "$base" in .|..) refuse "$given is not exactly a worktree root (it ends in $base)" ;; esac
	parent=$(cd -- "$(dirname -- "$given")" && pwd -P) || refuse "the folder above $given can't be entered"
	[ "$phys" = "${parent%/}/$base" ] || refuse "$given resolves to $phys, not to a folder of its own name"
	[ "$matches" -ne 0 ] || refuse "$given ($phys) is not a worktree root that git worktree list names"
	[ "$matches" -eq 1 ] || refuse "git worktree list names $phys for $matches worktrees (a listed folder was replaced by a symlink): nothing is resolved there"
	if [ "$removable" = removable ]; then
		[ -z "$locked" ] || refuse "$phys is locked ($lock_reason): nothing is removed; unlock it with git worktree unlock first if you mean to"
		[ -z "$nested" ] || refuse "another worktree is inside $phys ($nested): removing it would delete that one too; remove the inner one first"
		local inner
		inner=$(find "$phys" -mindepth 2 -name .git -print -quit 2>/dev/null) || refuse "$phys can't be searched for checkouts inside it: nothing is removed"
		[ -z "$inner" ] || refuse "another checkout is inside $phys ($(dirname -- "$inner")): removing it would delete that one too; move or remove it first"
	fi
	printf '%s' "$phys"
}

mode=setup
case "${1:-}" in
"") ;;
--names)
	mode=names
	[ $# -le 2 ] || usage
	target=$(resolve_worktree "${2-${PWD:-$(pwd)}}") || exit 1
	cd "$target" || refuse "$target can't be entered"
	# The folder can be swapped between the check and this cd: refuse unless the shell is in the
	# checked root itself. From here on every file is read from that root.
	[ "$(pwd -P)" = "$target" ] || refuse "after entering $target the shell is in $(pwd -P), not in the checked root (the folder changed after the check): nothing is resolved there"
	;;
--worktree | --removable)
	[ $# -eq 2 ] || usage
	if [ "$1" = --removable ]; then
		target=$(resolve_worktree "$2" removable) || exit 1
	else
		target=$(resolve_worktree "$2") || exit 1
	fi
	printf '%s\n' "$target"
	exit 0
	;;
*) usage ;;
esac

if [ "$mode" = names ]; then
	root=$target
else
	root=$(git rev-parse --show-toplevel 2>/dev/null) || refuse "$(pwd) is not inside a git checkout"
	cd "$root"
fi
git_dir=$(cd "$(git rev-parse --git-dir)" && pwd -P)
common_dir=$(cd "$(git rev-parse --git-common-dir)" && pwd -P)

if [ "$git_dir" = "$common_dir" ]; then
	[ "$mode" = names ] && refuse "$root is the main checkout: it has no worktree names, and its stack is never removed"
	echo "worktree-env: $root is the main checkout; it keeps the default stack. Nothing to do."
	exit 0
fi

# The components, from this worktree's own .claude/project.json.
command -v node >/dev/null 2>&1 || refuse "node is not on the PATH, so .claude/project.json can't be read"
desc=$(node "$LIB" describe "$root") || refuse "$root/.claude/project.json gives no components (above)"
slug=""
comp_name=() comp_path=() comp_suffix=() comp_env=() comp_ports=() comp_init=() comp_index=()
stacks=() locals=()
n=0
while IFS=$'\t' read -r kind idx cname cpath csuffix cstack cenv cports cinit clocal; do
	case "$kind" in
	slug) slug=$idx ;;
	comp)
		comp_index[n]=$idx comp_name[n]=$cname comp_path[n]=$cpath comp_suffix[n]=$csuffix
		comp_env[n]=$cenv comp_ports[n]=$cports comp_init[n]=$cinit
		[ "$cstack" = 1 ] && stacks+=("$n")
		[ "$clocal" = 1 ] && locals+=("$n")
		n=$((n + 1))
		;;
	esac
done <<<"$desc"
[ -n "$slug" ] || refuse "$root/.claude/project.json has no project slug"

# <path>/<file>, or <file> for the root component.
in_comp() { if [ "${comp_path[$1]}" = . ]; then printf '%s' "$2"; else printf '%s/%s' "${comp_path[$1]}" "$2"; fi; }

has_stack=1
if [ "${#stacks[@]}" -eq 0 ]; then
	# No Docker stack: no names to print (--names succeeds with none), and nothing Docker-side to
	# set up. Desktop components still get their test-worker share and the shared run state.
	[ "$mode" = names ] && exit 0
	if [ "${#locals[@]}" -eq 0 ]; then
		echo "worktree-env: no component in .claude/project.json runs a Docker stack or tests in the worktree (all are infra). Nothing to do."
		exit 0
	fi
	has_stack=0
fi
if [ "$has_stack" = 1 ]; then
	first=${stacks[0]}
	first_env=$(in_comp "$first" "${comp_env[$first]}")
fi

# The first 6 hex digits of the SHA-256 of a path (sha256sum on Linux and Git Bash, shasum on macOS).
path_hash() {
	local h
	if command -v sha256sum >/dev/null 2>&1; then
		h=$(printf '%s' "$1" | sha256sum | cut -c1-6)
	elif command -v shasum >/dev/null 2>&1; then
		h=$(printf '%s' "$1" | shasum -a 256 | cut -c1-6)
	else
		refuse "neither sha256sum nor shasum is on the PATH, so this worktree's Docker names can't be derived"
	fi
	case "$h" in
	[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]) printf '%s' "$h" ;;
	*) refuse "the path hash came out as '$h', not 6 hex digits" ;;
	esac
}

# Sets name (the compose project) for the worktree at physical path $1. Compose project and image
# names allow only [a-z0-9] joined by single separators.
derive_names() {
	local folder h
	folder=$(basename "$1" | tr '[:upper:]' '[:lower:]' | sed -e 's/[^a-z0-9]\{1,\}/-/g' -e 's/^-//' -e 's/-$//')
	folder=${folder:-worktree}
	h=$(path_hash "$1") || exit 1
	case "$folder" in
	"$slug"-*) name="$folder-$h" ;;
	*) name="$slug-$folder-$h" ;;
	esac
}
image_of() { printf '%s-%s' "$name" "${comp_suffix[$1]}"; }
tools_of() { printf '%s-%s-tools' "$name" "${comp_suffix[$1]}"; }

if [ "$mode" = names ]; then phys=$target; else phys=$(pwd -P); fi
derive_names "$phys"

# The main checkout's own names (its compose project and Makefile defaults): never a worktree's.
if [ "$has_stack" = 1 ]; then
	main_folder=$(basename "$(dirname "$common_dir")")
	reserved=("$slug")
	for i in "${stacks[@]}"; do reserved+=("$slug-${comp_suffix[$i]}" "$main_folder-${comp_suffix[$i]}-tools"); done
	derived=("$name")
	for i in "${stacks[@]}"; do derived+=("$(image_of "$i")" "$(tools_of "$i")"); done
	for r in "${reserved[@]}"; do
		for d in "${derived[@]}"; do
			[ "$d" != "$r" ] || refuse "the derived name $d is the main checkout's own; rename this worktree's folder"
		done
	done
fi

marker="# --- this worktree's own stack (scripts/worktree-env.sh, .claude/PARALLEL.md) ---"

# A component without a stack gets only a header (its worker line is appended below).
worktree_local_plain() {
	cat <<EOF
# Written by scripts/worktree-env.sh (.claude/PARALLEL.md): this worktree's share of the host's
# cores for test runs. Git-ignored; don't edit.
EOF
}

# A component's .worktree.local, exactly as setup writes it (--names compares byte for byte).
worktree_local() {
	cat <<EOF
# Written by scripts/worktree-env.sh (.claude/PARALLEL.md): this worktree's own image and tools
# container, so parallel worktrees never share them. Git-ignored; don't edit.
IMAGE := $(image_of "$1")
LIVE := $(tools_of "$1")
EOF
}

# The worker-count line setup appends (exactly `TEST_WORKERS ?= <digits>`); every other line stays.
WORKER_LINE='^TEST_WORKERS \?= [1-9][0-9]*$'
without_workers() {
	grep -v -E "$WORKER_LINE" || true
}

if [ "$mode" = names ]; then
	[ -f "$first_env" ] || refuse "$root/$first_env is missing: scripts/worktree-env.sh never ran in this worktree"
	markers=$(grep -c -F -x -- "$marker" "$first_env" || true)
	[ "$markers" = 1 ] || refuse "$root/$first_env has $markers blocks written by scripts/worktree-env.sh, not 1"
	# Every line form compose's dotenv reader takes as the key: `KEY=value` and `KEY: value`, with
	# leading spaces, an `export` prefix or spaces before the `=` / `:`.
	project_lines=$(grep -c -E '^[[:space:]]*(export[[:space:]]+)?COMPOSE_PROJECT_NAME[[:space:]]*[=:]' "$first_env" || true)
	[ "$project_lines" = 1 ] || refuse "$root/$first_env sets COMPOSE_PROJECT_NAME $project_lines times, not once"
	in_block=$(awk -v m="$marker" 'b {print} $0 == m {b = 1}' "$first_env" | grep -c -F -x -- "COMPOSE_PROJECT_NAME=$name" || true)
	if [ "$in_block" != 1 ]; then
		found=$(grep -E '^[[:space:]]*(export[[:space:]]+)?COMPOSE_PROJECT_NAME[[:space:]]*[=:]' "$first_env" | tr -d '\r')
		refuse "$root/$first_env has '$found' (outside or not as written by the block), not this worktree's COMPOSE_PROJECT_NAME=$name"
	fi
	out="COMPOSE_PROJECT_NAME=$name"
	for i in "${stacks[@]}"; do
		file=$(in_comp "$i" .worktree.local)
		[ -f "$file" ] || refuse "$root/$file is missing: rerun bash scripts/worktree-env.sh in this worktree"
		# The names part only: the worker-count line changes as worktrees come and go.
		cmp -s <(without_workers <"$file") <(worktree_local "$i") || refuse "$root/$file doesn't hold this worktree's own names (rerun bash scripts/worktree-env.sh to rewrite it)"
		out+=$'\n'"IMAGE_${comp_suffix[$i]}=$(image_of "$i")"$'\n'"TOOLS_${comp_suffix[$i]}=$(tools_of "$i")"
	done
	printf '%s\n' "$out"
	exit 0
fi

registry="$common_dir/$slug-worktree-slots"
lock="$common_dir/$slug-worktree-slots.lock"

# Atomic create-or-fail of directory $1. Not the system `mkdir`: uutils coreutils' (the default on
# Ubuntu 26.04) lets two racing calls on one path both succeed. Node's mkdirSync is mkdir(2) itself.
atomic_mkdir() { node -e 'try { require("fs").mkdirSync(process.argv[1]); } catch { process.exit(1); }' "$1" 2>/dev/null; }

# Two runs at once can't take the same slot.
tries=0
until atomic_mkdir "$lock"; do
	tries=$((tries + 1))
	if [ "$tries" -ge 50 ]; then
		echo "worktree-env: $lock has been held for 10s. If no other run is active, remove it and rerun." >&2
		exit 1
	fi
	sleep 0.2
done
trap 'rmdir "$lock" 2>/dev/null || true' EXIT

# Keep the slots of worktrees that still exist; find this one's.
touch "$registry"
kept=$(mktemp)
slot=""
own_name=$name
while IFS=$'\t' read -r s path; do
	[ -n "$s" ] && [ -n "$path" ] && [ -d "$path" ] || continue
	printf '%s\t%s\n' "$s" "$path" >>"$kept"
	if [ "$path" = "$root" ]; then
		slot=$s
	elif [ "$has_stack" = 1 ]; then
		# Unique by construction: refuse a hash collision with another live worktree.
		derive_names "$(cd "$path" && pwd -P)"
		if [ "$name" = "$own_name" ]; then
			rm -f "$kept"
			refuse "$path already uses the compose project $own_name (a path-hash collision); move this worktree to another path"
		fi
	fi
done <"$registry"
derive_names "$phys"

if [ -z "$slot" ]; then
	for s in $(seq 1 99); do
		if ! cut -f1 "$kept" | grep -qx "$s"; then
			slot=$s
			break
		fi
	done
	if [ -z "$slot" ]; then
		rm -f "$kept"
		echo "worktree-env: all 99 slots are in use; remove finished worktrees first." >&2
		exit 1
	fi
	printf '%s\t%s\n' "$slot" "$root" >>"$kept"
fi
cat "$kept" >"$registry"
rm -f "$kept"

# Every component's port keys and their ports: component c, k-th key -> 20000 + slot*100 + c*10 + k.
base=$((20000 + slot * 100))
port_keys="" port_block="" port_lines=""
for ((i = 0; i < n; i++)); do
	[ "${comp_ports[$i]}" != - ] || continue
	k=0
	IFS=, read -r -a keys <<<"${comp_ports[$i]}"
	for key in "${keys[@]}"; do
		port=$((base + comp_index[i] * 10 + k))
		port_keys+="${port_keys:+|}$key"
		port_block+="${port_block:+$'\n'}$key=$port"
		port_lines+=$(printf '\n  %-17s 127.0.0.1:%s   (%s)' "$key" "$port" "${comp_name[$i]}")
		k=$((k + 1))
	done
done

# Rewrites the given KEY=value lines under one marker at the end of a file, keeping every other line.
set_keys() {
	local file=$1 keys=$2 block=$3 tmp
	tmp=$(mktemp)
	if [ -n "$keys" ]; then
		grep -v -E "^($keys)=" "$file" | grep -v -F -x "$marker" >"$tmp" || true
	else
		grep -v -F -x "$marker" "$file" >"$tmp" || true
	fi
	# $(...) drops a trailing newline, so this is non-empty only when one is missing.
	if [ -s "$tmp" ] && [ -n "$(tail -c 1 "$tmp")" ]; then echo >>"$tmp"; fi
	if [ -n "$block" ]; then printf '%s\n%s\n' "$marker" "$block" >>"$tmp"; else printf '%s\n' "$marker" >>"$tmp"; fi
	cat "$tmp" >"$file"
	rm -f "$tmp"
}

for i in "${stacks[@]+"${stacks[@]}"}"; do
	env_file=$(in_comp "$i" "${comp_env[$i]}")
	mkdir -p "$(dirname "$env_file")"
	if [ ! -f "$env_file" ]; then
		if [ -f "$env_file.example" ]; then cp "$env_file.example" "$env_file"; else : >"$env_file"; fi
	fi
	if [ "$i" = "$first" ]; then
		set_keys "$env_file" "COMPOSE_PROJECT_NAME${port_keys:+|$port_keys}" "COMPOSE_PROJECT_NAME=$name${port_block:+$'\n'$port_block}"
	else
		set_keys "$env_file" "$port_keys" "$port_block"
	fi
	worktree_local "$i" >"$(in_comp "$i" .worktree.local)"
done
for i in "${locals[@]}"; do
	case " ${stacks[*]-} " in *" $i "*) continue ;; esac
	worktree_local_plain >"$(in_comp "$i" .worktree.local)"
done

# Worker counts: this worktree's share of the host's cores, in every live worktree's files (the
# registry lists them, this one included), after keeping `reserve` cores free.
cores=${HOST_CORES:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 1)}
case "$cores" in '' | *[!0-9]*) cores=1 ;; esac
cores=$((10#$cores)) # base 10: a leading 0 is not octal
if [ "$cores" -ge 8 ]; then reserve=3; elif [ "$cores" -ge 5 ]; then reserve=2; else reserve=0; fi
usable=$((cores - reserve))
live=$(grep -c . "$registry" || true)
workers=$((usable / (live > 0 ? live : 1)))
[ "$workers" -ge 1 ] || workers=1
# Replaces the worker line of one .worktree.local, keeping the rest; a missing file is skipped.
# Written to a temp file in the same folder and moved over it, so a `make` reading another
# worktree's file at that moment sees the old or the new file, never a partly written one.
set_workers() {
	local file=$1 tmp
	[ -f "$file" ] || return 0
	tmp=$(mktemp "$file.XXXXXX")
	without_workers <"$file" >"$tmp"
	printf 'TEST_WORKERS ?= %s\n' "$workers" >>"$tmp"
	chmod 644 "$tmp"
	mv -f "$tmp" "$file"
}
while IFS=$'\t' read -r _ path; do
	for i in "${locals[@]}"; do set_workers "$path/$(in_comp "$i" .worktree.local)"; done
done <"$registry"

# Run state (the usage gate's hold, etc.) lives in $CLAUDE_PROJECT_DIR/.claude/state: every
# worktree uses the main checkout's. The run level is per checkout (`.run-level`), not here.
main_state="$(dirname "$common_dir")/.claude/state"
# A `.claude/state/` ignore pattern matches a folder, not this symlink: ignore it for every
# worktree (info/exclude is shared), so the clean-tree checks still pass.
exclude="$common_dir/info/exclude"
grep -qx '/.claude/state' "$exclude" 2>/dev/null || {
	mkdir -p "$common_dir/info"
	echo '/.claude/state' >>"$exclude"
}
state_note="shared with $main_state"
if [ "$(basename "$common_dir")" != ".git" ]; then
	state_note="own (the main checkout isn't a normal clone, so there is no main state to share)"
elif [ -L .claude/state ]; then
	:
else
	mkdir -p "$main_state" .claude
	if [ -d .claude/state ]; then
		cp -n .claude/state/* "$main_state"/ 2>/dev/null || true
		rm -r .claude/state
	fi
	if ! ln -s "$main_state" .claude/state 2>/dev/null || [ ! -L .claude/state ]; then
		rm -rf .claude/state
		mkdir -p .claude/state
		state_note="own (symlinks are unavailable here, so the run state is per worktree)"
	fi
fi

# Each component's own worktree-init target (e.g. fetch a test-selection cache), once per run.
init_lines=""
for ((i = 0; i < n; i++)); do
	[ "${comp_init[$i]}" = 1 ] || continue
	if said=$(make -s -C "${comp_path[$i]}" worktree-init 2>&1); then
		note=$(printf '%s\n' "$said" | tail -n 1)
		note="ok${note:+ ($note)}"
	else
		# The target's own last line, not make's `make: *** [...] Error N`.
		note=$(printf '%s\n' "$said" | grep -v -E '^g?make(\[[0-9]+\])?: \*\*\*' | tail -n 1 || true)
		note="failed: ${note:-$(printf '%s\n' "$said" | tail -n 1)}"
		echo "worktree-env: warning: make -C ${comp_path[$i]} worktree-init $note" >&2
	fi
	init_lines+=$(printf '\n  %-17s %s' "init ${comp_name[$i]}" "$note")
done

image_lines="" tools_list=""
for i in "${stacks[@]+"${stacks[@]}"}"; do
	image_lines+=$(printf '\n  %-17s %s' "image ${comp_suffix[$i]}" "$(image_of "$i")")
	tools_list+="${tools_list:+ / }$(tools_of "$i")"
done

if [ "$has_stack" = 1 ]; then
	stack_lines=$(printf '\n  compose project   %s   (network: %s_default)%s%s\n  tools containers  %s' "$name" "$name" "$port_lines" "$image_lines" "$tools_list")
else
	stack_lines=$(printf '\n  docker stack      none (no component runs one)')
fi
cat <<EOF
worktree-env: $root (slot $slot)${stack_lines}
  test workers      $workers per worktree ($cores cores, $reserve kept free / $live live worktrees)
  run state         $state_note${init_lines}
EOF
