# 005 — development plan

run: quick · round 1 · mode: build · plan review: yes · branch `task/005-openconnect-argument-builder-and-pinned-root-owned-openconnect`

No new crate or tool. `nix` (already a `helper` dependency, features `fs`, `signal`, `user`) gives
`killpg`; `std::os::unix::process::CommandExt::process_group` is std. `/bin/realpath` (macOS 13+,
the bundle's minimum) resolves the Homebrew symlink in the install script.

## Architecture & Design

### Pieces and where they live

| Piece | File | Layer / runs on | Role |
| --- | --- | --- | --- |
| Pinned paths | new `crates/core/src/openconnect/paths.rs` | core, pure | `PRIVILEGED_HELPER_TOOLS = "/Library/PrivilegedHelperTools"`, `OPENCONNECT = concat!("/Library/PrivilegedHelperTools/", env!("OCUI_BUNDLE_ID"), ".openconnect")`, `VPNC_SCRIPT = concat!(…, ".vpnc-script")` (`&'static str`; the bundle id charset `[a-z0-9.-]` is already enforced by `core/build.rs`). |
| Argument builder | new `crates/core/src/openconnect/args.rs` | core, pure | `pub enum AuthInput { Password, Cookie }` (unit variants, `Copy`, `#[non_exhaustive]`; `AuthInput::ALL`); `pub fn build(profile: &ProfileFields, auth: AuthInput) -> Vec<OsString>`. A private `enum Flag` (`Protocol, User, AuthGroup, PasswdOnStdin, CookieOnStdin, NonInter, ServerCert, ReconnectTimeout, Script`) with `fn name(self) -> &'static str`; a private `fn valued(flag: Flag, value: &str) -> OsString` that returns the one token `--<name>=<value>`; `fn bare(flag) -> OsString` for `--passwd-on-stdin`, `--cookie-on-stdin`, `--non-inter`. Then `"--"`, then `profile.server_url().as_str()`. |
| Version rule | new `crates/core/src/openconnect/version.rs` | core, pure | `pub struct OpenconnectVersion { minor: u16 }` (`minor()` getter); `pub fn parse_version_output(stdout: &[u8]) -> Result<OpenconnectVersion, VersionError>` (first line only, see _Version rule_); constants `VERSION_DEADLINE = Duration::from_secs(5)`, `MAX_VERSION_OUTPUT = 4096` bytes. |
| Pin rule | new `crates/core/src/openconnect/pin.rs` | core, pure | `pub struct FileMeta { kind: FileKind, uid: u32, mode: u32 }`, `pub enum FileKind { Regular, Directory, Symlink, Other }`, `pub enum PinnedFile { Openconnect, VpncScript }`, `pub enum PinReason` (closed, see _Guards_), `pub fn check_pinned(file: Option<FileMeta>, parent: Option<FileMeta>, root_uid: u32) -> Result<(), PinReason>`. Pure, so each refusal (including parent owned by another uid while the file is root-owned, which a non-root test can't plant) is tested without the file system. |
| Module root | new `crates/core/src/openconnect/mod.rs` | core | Re-exports; module doc. `crates/core/src/lib.rs` gains `pub mod openconnect;`. |
| `verify()` and `Verified` | new `crates/helper/src/platform/openconnect.rs` (+ `pub mod openconnect;` in `platform/mod.rs`) | Helper, blocking; 006 calls it through `tokio::task::spawn_blocking` off the accept loop | `pub fn verify() -> Result<Verified, VerifyError>` = private `verify_with(&Pins::PRODUCTION, 0, VERSION_DEADLINE)`. `verify_with` lstat's each file and its parent (`std::fs::symlink_metadata` + `MetadataExt::{uid, mode}`), maps them to `FileMeta`, runs `check_pinned` for the openconnect copy then the vpnc-script copy (nothing is run before both pass), then `run_version(path, deadline)`. `Verified { openconnect: PathBuf, vpnc_script: PathBuf, version: OpenconnectVersion }` has private fields, no `Default`/`Clone`/`From`, getters only. `crates/helper/src/lib.rs`: `pub use platform::openconnect::{Verified, VerifyError, verify};`. |
| Install | `packaging/helper-install.sh` | root under `sudo` (tests: the user with `--prefix`) | Resolve, stage, version-check, then copy the two files (see _Install_). Uninstall adds two `remove_file` calls. |
| Shared version table | `crates/test-support/src/lib.rs` | dev-only | `pub const OPENCONNECT_VERSION_SHAPES: &[(&str, Option<u16>)]` used by the core rule test and the install-script test, so the Rust rule and the bash regex are checked against the same rows. |

No new IPC message, no new Helper flag, no new log file. Nothing calls `verify()` in production yet
(006 does). The Agent is unchanged.

### `build` token order (closed list, §2)

```text
--protocol=<Protocol::as_str()>
--user=<Username>
[--authgroup=<AuthGroup>]                  only when set
--passwd-on-stdin | --cookie-on-stdin      AuthInput::Password | AuthInput::Cookie (exhaustive match)
--non-inter
[--servercert=<Fingerprint>]               only when set (pin-sha256:…)
[--reconnect-timeout=<ReconnectTimeout::secs()>]   only when set
--script=<paths::VPNC_SCRIPT>              always; no parameter can change it
--
<ServerUrl::as_str()>                      the normalized https://… from 001
```

Inputs are only 001's validated types (`&ProfileFields`, whose fields are `Username`, `AuthGroup`,
`Protocol`, `ServerUrl`, `Fingerprint`, `ReconnectTimeout`); there is no `&str` entry point.
`AuthInput` has no field, so a secret can't be passed to `build`. openconnect runs `--script`
through `/bin/sh -c`; the pinned path holds only `[A-Za-z0-9/._-]` (bundle id charset), asserted
by a test.

### Version rule (Rust and bash alike)

The first line of stdout (bytes up to the first `\n`, at most `MAX_VERSION_OUTPUT` bytes read)
must be `OpenConnect version v9.` followed by 1–4 ASCII digits, then either the end of the line
or a byte that is not a digit (so `v9.21`, `v9.12-3-gabc`, `v9.21\r` pass; `v9.`, `v90.1`,
`v9.12345`, `v8.20`, `v10.0`, empty, a lower-case or localized prefix, a leading space fail). The
child runs with `env_clear()` plus `PATH=/usr/bin:/bin` and no `LANG`/`LC_*`, so openconnect's
gettext prints the C-locale (English) prefix. The child must also exit 0. Bash form:
`[[ $first =~ ^OpenConnect\ version\ v9\.[0-9]{1,4}([^0-9].*)?$ ]]`.

### `run_version` (Helper, `platform/openconnect.rs`)

`Command::new(path).arg("--version").env_clear().env("PATH", "/usr/bin:/bin").current_dir("/")
.stdin(null).stderr(null).stdout(piped).process_group(0)` — no shell. A reader thread reads at
most `MAX_VERSION_OUTPUT` bytes and sends them on a channel. The caller polls `try_wait` every
20 ms until `deadline`; past it → `killpg(pgid, SIGKILL)`, `wait()`, `Err(VersionTimeout)`. The
output is taken with `recv_timeout(remaining)` (a grandchild holding the pipe can't stall it; at
the deadline → `VersionTimeout`). Spawn error → `VersionSpawn(io::ErrorKind)`; non-zero exit or
signal → `VersionExit`; rule miss → `VersionUnsupported`. After any outcome the process group is
killed (`killpg` ignoring `ESRCH`) so no grandchild outlives `verify()`.

### Logging (§9b, 003)

`verify()` logs one `warn` per refusal: `event="openconnect_refused" file=<"openconnect" |
"vpnc_script"> reason=<PinReason::as_str()>` (snake_case closed list). No path, no `--version`
output, no file contents; `VerifyError`'s `Display` carries the same two fields only (plus the
uid/mode numbers for the owner/mode reasons).

### Install (`packaging/helper-install.sh install`)

Check phase (exit 2, before any change under the prefix or any `launchctl` call; also under
`--dry-run`):

1. `hit=$(command -v openconnect)` on the script's `PATH` (sudo keeps the caller's `PATH` on a
   default macOS sudoers; Homebrew puts `/opt/homebrew/bin` or `/usr/local/bin` there). Empty →
   refuse `openconnect not found on PATH (brew install openconnect)`.
2. `hit` must pass `valid_abs_path`; `real=$(/bin/realpath "$hit")` must pass `valid_abs_path`,
   be a regular file and executable. The Homebrew prefix is `dirname(dirname(hit))`
   (`/opt/homebrew`, `/usr/local`); `script_src=<prefix>/etc/vpnc/vpnc-script`, resolved the same
   way, must be a regular file. Else refuse with the path.
3. `stage=$(mktemp -d "${TMPDIR:-/tmp}/ocui-install.XXXXXX")` (0700, `trap 'rm -rf "$stage"' EXIT`);
   `cp "$real" "$stage/openconnect"`, `cp "$script_src_real" "$stage/vpnc-script"`.
4. Run `env -i PATH=/usr/bin:/bin "$stage/openconnect" --version` in the background with stdout
   to `$stage/version.out` (stderr to `/dev/null`); poll `kill -0` every 0.1 s for 5 s; still
   running → `kill -9`, refuse `openconnect --version did not finish within 5 s`. Non-zero exit or
   a first line (`head -c 4096 | IFS= read -r first`) outside the rule → refuse
   `openconnect at <real> is not v9.x (OpenConnect version v9.N required)`. The checked bytes are
   the staged bytes, and only the staged bytes are installed (no re-read of the Homebrew file).

Change phase (after `unload`, before the Helper binary copy), per file F in (openconnect,
vpnc-script): `clear_tmp "$F.new"`, `run cp "$stage/F" "$F.new"`, `run chmod 0755 "$F.new"`,
`own_root_wheel "$F.new"`, `replace "$F.new" "$F"` — the same helpers 002 uses for the Helper
binary. `paths()` gains `OC_BIN=$HELPER_DIR/$BUNDLE_ID.openconnect` and
`OC_SCRIPT=$HELPER_DIR/$BUNDLE_ID.vpnc-script`. Uninstall: `remove_file "$OC_BIN"`,
`remove_file "$OC_SCRIPT"` after the Helper binary (closed list of removed paths becomes: Helper
binary, plist, openconnect copy, vpnc-script copy, socket directory).

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list | Default branch |
| --- | --- | --- | --- | --- | --- |
| G1 argv closed list | By construction: `build` takes only 001's validated types; each value goes through `valued()` into one `OsString`; `AuthInput` is a field-less enum matched exhaustively; `--script` value is a `const`; `--` precedes the URL. | argv = exactly the §2 tokens in §2 order, each value one token, no secret. | Protects against a Profile value becoming an extra openconnect option (`--script`, `--setuid`, `-s`, `--config`) and a secret visible in `ps`. Does not protect against openconnect itself misparsing a `--flag=value` token (it uses `getopt_long`). | `--protocol=`, `--user=`, `--authgroup=`, `--passwd-on-stdin`, `--cookie-on-stdin`, `--non-inter`, `--servercert=`, `--reconnect-timeout=`, `--script=`, `--`, then the URL. | There is no input path outside the typed fields; the exhaustive table test (T1) refuses any token whose prefix is not on the list, using a list literal written in the test, not imported from `args.rs`. |
| G2 pinned files | Parsed check: `lstat` metadata → `FileMeta` → pure `check_pinned` (core); then `--version` run → `parse_version_output`. `Verified` is constructible only inside `verify_with` (private fields, private fn). | The Helper runs openconnect only from a `Verified`, which exists only after both pinned files and their parent passed every check and the binary printed a v9.x first line within 5 s. | Protects against a user-writable or user-swappable openconnect / vpnc-script run as root. Does not protect against Homebrew's user-writable dylibs the copy loads (Known limit 1) or a grandparent directory (`/Library`) being writable (Known limit 5). | `FileKind::Regular` ∧ `uid == root_uid` ∧ `mode & 0o022 == 0`, parent `FileKind::Directory` ∧ `uid == root_uid` ∧ `mode & 0o022 == 0`, then exit 0 ∧ first line matches the version rule. | `check_pinned` matches the passing shape positively (`match (kind, …) { (Regular, …) if … => Ok, _ => Err }`); every other `FileKind` (incl. `Other`: fifo, socket, device) and an absent file refuse. `parse_version_output` returns `Ok` only on the matching prefix; everything else is `Unsupported`. Unknown-construct tests: T12 (a fifo, a socket at the pinned path → `NotRegular`), T14 (a made-up first line `OpenConnect version v9 21` defined in the test). |
| G3 install source | Bash checks on the resolved paths + the shared version regex on the staged copy. | Only a v9.x openconnect (and the vpnc-script next to its prefix) reaches the pinned paths, and the bytes checked are the bytes installed. | Protects against installing a missing / wrong-version binary and a swap between check and copy. Does not protect against a malicious Homebrew install the admin chose (trusted at install time). | `command -v openconnect` hit with `valid_abs_path` charset → real regular executable file; `<prefix>/etc/vpnc/vpnc-script` real regular file; staged `--version` exits 0 within 5 s with a matching first line. | Each check is `cond || refuse …` (exit 2); anything not matching passes no branch to the copy. |

`PinReason` (closed): `Missing`, `Stat` (lstat error other than not-found; carries `io::ErrorKind`
in `VerifyError`), `Symlink`, `NotRegular`, `NotRootOwned`, `Writable`, `ParentNotDirectory`,
`ParentNotRootOwned`, `ParentWritable`. `VerifyError` = `Pin { file: PinnedFile, reason:
PinReason, … }` | `VersionSpawn(ErrorKind)` | `VersionTimeout` | `VersionExit` |
`VersionUnsupported`; `VerifyError::reason() -> &'static str` gives 006 the kind only.

## Test Table

All `status: planned`. Core rows run without macOS-only APIs; Helper rows use temp dirs.

| # | source | test | red → green assertion | status |
| --- | --- | --- | --- | --- |
| T1 | AC1, §13 line 1, §8 "flags absent, order fixed", G1 | `core::openconnect::args::tests::every_field_combination_matches_the_token_list` | For 7 protocols × authgroup {None, `Group A`} × fingerprint {None, valid pin} × timeout {None, 60} × `AuthInput::ALL` (112 cases): `build(...) == expected` where `expected` is assembled in the test from literals; every token before `--` equals one of the bare flags or starts with one of the valued prefixes in a list literal in the test; `--` appears once, at `len-2`; last token is the URL. Red: no `build`. | planned |
| T2 | AC3, §13 line 2 | `args::tests::each_protocol_maps_to_its_value` | `Anyconnect→--protocol=anyconnect`, `Gp→gp`, `Pulse→pulse`, `Nc→nc`, `F5→f5`, `Fortinet→fortinet`, `Array→array`; argv[0] for each. | planned |
| T3 | AC2, §13 line 3, §8b G1 password | `args::tests::planted_password_never_in_argv` | A `SecretString` `PLANTED-pw-7d1e` exists in the test; for both `AuthInput`s and every combination: no token contains it; exactly one of `--passwd-on-stdin` / `--cookie-on-stdin` and it matches the variant. | planned |
| T4 | AC4, FR-RECON-001 | `args::tests::reconnect_timeout_flag` | `Some(60)` → contains `--reconnect-timeout=60` right before `--script=`; `None` → no token starts with `--reconnect-timeout`; boundaries `10`, `3600` → `=10`, `=3600`. | planned |
| T5 | AC5 | `args::tests::script_is_pinned_and_url_is_normalized` | `--script=` + `paths::VPNC_SCRIPT` in every case; input `HTTPS://VPN.Example.com:8443/a/b` → last token `https://vpn.example.com:8443/a/b` (001's stored form), one token after `--` (§8 URL with path and port). | planned |
| T6 | §8b G1 shapes, §13 line 4, §8 "never as two tokens" | `args::tests::hostile_values_stay_one_token` | (a) `Username::try_from("--script=/tmp/x")` → `Err(LeadingDash)`; private `valued(Flag::User, "--script=/tmp/x")` → the single token `--user=--script=/tmp/x`. (b) `ServerUrl::try_from("-s /tmp/x")` → `Err` (LeadingDash). (c) username `a --script=/tmp/x` (valid in 001) → one token `--user=a --script=/tmp/x`, no token equals `--script=/tmp/x`. (d) auth group `Group A` → one token `--authgroup=Group A`. (e) no `AuthInput` yields argv without a stdin flag (exhaustive over `AuthInput::ALL`). | planned |
| T7 | §2 paths, AC5 | `core::openconnect::paths::tests::pinned_paths` | `OPENCONNECT == "/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.openconnect"`, `VPNC_SCRIPT == ".../dev.ofsazib.openconnect-ui.vpnc-script"`, both start with `PRIVILEGED_HELPER_TOOLS/` + `BUNDLE_ID`, both match charset `[A-Za-z0-9/._-]` (checked by `chars().all`). | planned |
| T8 | AC6 version, §13 line 6, §8 v10.0, §8 extra lines / localized | `core::openconnect::version::tests::shapes` | Every row of `OPENCONNECT_VERSION_SHAPES` (v9.21 → `Some(21)`, `v9.12-3-gabc` → 12, `v9.0` → 0, `v9.21\r`, `v9.21\nUsing GnuTLS…` → 21; `v8.20`, `v10.0`, `v9.`, `v90.1`, `v9.12345`, empty, `openconnect version v9.21`, `OpenConnect-Version v9.21` (localized stand-in), ` OpenConnect version v9.21`, `garbage\nOpenConnect version v9.21`, invalid UTF-8 `\xff` → `None`). | planned |
| T9 | G2 pure rule, AC6 owner/mode/parent | `core::openconnect::pin::tests::check_pinned_table` | Table over `FileMeta` values with `root_uid = 0`: passing shape → `Ok`; file `None` → `Missing`; `Symlink` → `Symlink`; `Directory` / `Other` → `NotRegular`; uid 501 → `NotRootOwned`; modes `0o775`, `0o757`, `0o722`, `0o777` → `Writable`; `0o755`, `0o555`, `0o4755` → `Ok` (the rule refuses write bits only; setuid is listed so that is explicit); parent `None`/`Symlink`/`Regular` → `ParentNotDirectory`; parent uid 501 with root-owned file → `ParentNotRootOwned`; parent `0o777`, `0o775`, `0o1777` → `ParentWritable`; check order (symlink file in writable parent → `Symlink`). | planned |
| T10 | AC6 missing, §4c "pinned copy deleted → Missing" | `helper::platform::openconnect::tests::missing_file_is_refused` | Temp dir, no file → `Err(Pin{Openconnect, Missing})`; openconnect present but vpnc-script missing → `Pin{VpncScript, Missing}`, and the openconnect marker file absent (not run). | planned |
| T11 | §8b G2 shapes, §13 line 5 | `platform::openconnect::tests::guard2_shapes_refused_without_running` | Each planted openconnect is a `#!/bin/sh` script that `touch`es `<tmp>/marker` and prints `OpenConnect version v9.21`. `root_uid = me()` unless noted. Shapes → reason: symlink at the pinned path to `/bin/sh` → `Symlink`; symlink to the marker script → `Symlink`; hard link of a user-owned file, `root_uid = me()+1` → `NotRootOwned`; mode 0775 → `Writable`; mode 0757 → `Writable`; parent dir 0777 → `ParentWritable`; a directory at the pinned path → `NotRegular`; the same shapes at the vpnc-script path. Each: exact error, marker absent. | planned |
| T12 | G2 default branch (unknown construct) | `platform::openconnect::tests::fifo_and_socket_are_not_regular` | A fifo (`nix::unistd::mkfifo`) and a bound Unix socket at the pinned path → `NotRegular`, nothing run. | planned |
| T13 | §13 line 6 v9.21 pass, AC7 handle | `platform::openconnect::tests::v9_fake_returns_the_handle` | Fake printing `OpenConnect version v9.21`, mode 0755, `root_uid = me()` → `Ok(v)`, `v.version().minor() == 21`, `v.openconnect()` / `v.vpnc_script()` are the temp paths; marker present (it ran once). | planned |
| T14 | §13 line 6 refusals, AC6 version | `platform::openconnect::tests::bad_versions_refused` | Fakes printing `OpenConnect version v8.20` → `VersionUnsupported`; `v10.0` → `VersionUnsupported`; nothing → `VersionUnsupported`; made-up `OpenConnect version v9 21` → `VersionUnsupported`; v9.21 then `exit 3` → `VersionExit`; a non-executable 0644 file → `VersionSpawn(PermissionDenied)`. | planned |
| T15 | AC6 5 s deadline, §13 10 s sleep | `platform::openconnect::tests::slow_version_times_out_and_is_killed` | Fake: `echo $$ > pid; sleep 10 & wait` (a grandchild holds stdout). With the production `VERSION_DEADLINE` (5 s): `Err(VersionTimeout)`, elapsed in `[5 s, 7 s)`; afterwards `kill(pid, 0)` → `ESRCH` and the grandchild `sleep` is gone (`pgrep -g <pgid>` empty). Race test: never a flake. | planned |
| T16 | §9b 003 logging | `platform::openconnect::tests::refusal_logs_reason_not_contents` | `capture_logs()`; fake printing `OpenConnect version v8.20 MARKER-out-91` → log has `event="openconnect_refused"`, `file="openconnect"`, `reason="version_unsupported"`, no `MARKER-out-91`, no temp path; a `Writable` refusal logs `reason="writable"`; `VerifyError` `Display` has no marker. | planned |
| T17 | AC7 by construction | doctest `compile_fail` on `helper::Verified` | `helper::Verified { openconnect: .., vpnc_script: .., version: .. }` fails to compile (private fields); the type has no `new`/`Default`/`From` (reviewed in the diff; `verify_with` is a private fn of the module). | planned |
| T18 | AC8 copies, §13 line 7 | `install_script::install_copies_openconnect_and_vpnc_script` | `Env` now plants a fake Homebrew under `<tmp>/brew` (`Cellar/openconnect/9.21/bin/openconnect` real file printing v9.21, `bin/openconnect` → symlink to it, `etc/vpnc/vpnc-script`) and puts `<tmp>/brew/bin` on `PATH`. After install: `<P>/Library/PrivilegedHelperTools/<id>.openconnect` and `.vpnc-script` are regular files, mode 0755, bytes equal to the sources; `assert_installed_tree` lists them; the paths equal `paths::OPENCONNECT` / `VPNC_SCRIPT` with the prefix stripped. As root (stub `id`): the chown log has `root:wheel <id>.openconnect.new` and `root:wheel <id>.vpnc-script.new`. | planned |
| T19 | AC8 uninstall, §13 line 7, §9b closed list | `install_script::uninstall_removes_exactly_five_paths` (renamed from `…three…`) | Snapshot after install minus Helper binary, plist, openconnect copy, vpnc-script copy, socket dir (+ its socket) == snapshot after uninstall; sibling files (`com.other.helper`, `com.other.plist`, log) unchanged. Plus `uninstall_unlinks_a_symlink_at_openconnect_and_keeps_its_target` and a directory at the openconnect path → left in place, exit 1. | planned |
| T20 | AC8 refusal, §13 line 8 | `install_script::install_refuses_missing_or_wrong_openconnect` | Rows (each exit 2, prefix snapshot unchanged, launchctl log empty, stage dir gone from `TMPDIR`): no openconnect on `PATH`; fake printing `v8.20`; `v10.0`; nothing; `exit 3`; sleeps 10 s (exit 2 within 7 s); vpnc-script missing; vpnc-script is a directory; openconnect hit in a dir with a space (`valid_abs_path` refuses). Also run under `--dry-run`: same refusals. | planned |
| T21 | Rust/bash parity | `install_script::version_rule_matches_core` | For each row of `OPENCONNECT_VERSION_SHAPES` without `\r`/invalid UTF-8 (bash `echo` limits; those two rows are covered by T8 only): the install exits 0 for `Some`, 2 for `None`. | planned |
| T22 | §8 Intel Mac | `install_script::install_resolves_a_usr_local_layout` | Fake Homebrew at `<tmp>/usr/local/{bin,Cellar,etc/vpnc}` (Intel layout) on `PATH` → both copies installed from it. | planned |
| T23 | §4c / §8 known limit 3, staged bytes | `install_script::reinstall_replaces_the_pinned_copy` | Install with v9.21 fake, change it to print v9.22 with other bytes, reinstall → pinned copy bytes equal the new fake; existing pinned copy left intact while the new one is refused (v8 fake → exit 2, old copy bytes unchanged). | planned |
| T24 | existing 002 rows (§9b) | `install_script::*` (all existing tests) | Updated expectations only: installed tree gains two files; dry-run prints `+ cp <stage>/openconnect …` lines (stage path normalised by setting `TMPDIR=<tmp>/t` and stripping the `ocui-install.XXXXXX` name); `refused_inputs_exit_2_and_change_nothing` unchanged rows still pass. | planned |
| T25 | Makefile recipe | `install_script::make_helper_install_builds_only_the_helper` | Unchanged assertions (recipe text unchanged); help text of `helper-uninstall` mentions the openconnect copies (`make help` grep is not used; reviewed in diff). | planned |
| T26 | §13 line 9 "core builder tested without macOS" | — | `N/A — structural`: `ocui_core::openconnect` uses no `cfg(target_os)` item and no OS crate; T1–T9 run in core. | planned |
| T27 | §13 line 10 UI thread, OS states | — | `N/A — Helper-side and pure code; no UI` (per the task doc). | planned |
| T28 | §11 QA (root-owned positive case) | human QA | `N/A — needs root`: after `make helper-install`, `ls -l /Library/PrivilegedHelperTools/` shows both copies root:wheel 0755, the copy prints v9.x; `brew uninstall openconnect; make helper-install` refuses. | planned |

## Threat & Probe Matrix

| Probe | Expected | Test |
| --- | --- | --- |
| Value with `=`/space/leading text that looks like a flag (`a --script=/tmp/x`, `Group A`) | one `--flag=value` token | T6 |
| URL that looks like a flag | refused at 001; `--` keeps any URL positional | T6, T1 |
| Secret in argv | impossible: no input carries one | T3 |
| Pinned path swapped for a symlink to `/bin/sh` | `Symlink`, nothing run | T11 |
| User-owned file hard-linked in | `NotRootOwned` | T11 |
| Group-/world-writable file (0775, 0757) or parent (0777, sticky 1777) | `Writable` / `ParentWritable` | T9, T11 |
| fifo / socket / directory at the path (unknown kinds) | `NotRegular` | T12, T11 |
| Parent owned by another uid, file root-owned | `ParentNotRootOwned` | T9 |
| `--version` hangs, forks a child that keeps the pipe | `VersionTimeout` at 5 s, whole group killed | T15 |
| `--version` floods output | at most 4096 bytes read; first line rule | T8 (cap in `parse`), T14 |
| Localized / extra lines / CRLF / v10 / v8 / empty | first line rule | T8, T21 |
| Version output reaching logs | never; reason only | T16 |
| Install: source swapped after the version check | installs only the staged bytes it checked | T23 (staged copy is the source of the install `cp`; diff review) |
| Install: missing openconnect / vpnc-script, wrong version, slow version | exit 2, nothing changed | T20 |
| Uninstall removes a path outside the closed list | no | T19 |

State matrix (security_sensitive): no route × proof × state here — the guard has no session, role
or lock. The pinned-file "states" are the T9/T11 table (present, absent, symlink, dir, other,
owner, mode, parent owner, parent mode) × the two files (T11 runs each shape for both).

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `helper-install.sh install` — Helper binary copy (002) | writes into `/Library/PrivilegedHelperTools` | yes, unchanged; shares `clear_tmp`/`replace` | T24 |
| `helper-install.sh uninstall` | removes from the same dir | yes | T19 |
| Agent / Helper code that spawns a process | runs a program as root | none exists (`grep -rn "Command::new\|process::Command" crates/*/src` → no hit; only `platform/openconnect.rs` after this task) | T17 (006 must use `Verified`) |
| 025's vpnc-wrapper (future) | replaces `--script=` | not in this task | Known limit 6 |
| Script tool lookups via the caller's `PATH` under sudo (`cp`, `chmod`, `launchctl`, …; 002) | root runs a `PATH`-resolved tool | no (pre-existing, 002) | Known limit 7 |

## Outbound order

The only outbound action is running `openconnect --version` (Helper) and the staged copy's
`--version` (install). Helper: both files' metadata checks run before the one run; any refusal →
zero runs (T10, T11, T12 assert the marker is absent). Install: every check-phase refusal happens
before any write under the prefix and before `launchctl` (T20 asserts the snapshot and an empty
`launchctl` log). The single deadline (5 s) is checked in the poll loop; no requeue paths.

## Known limits

1. The pinned binary still loads Homebrew's dylibs (GnuTLS etc.) from user-writable paths (task §8).
2. Only openconnect v9.x is accepted (task §8).
3. After `brew upgrade openconnect` the Helper keeps the old copy until `make helper-install` is re-run (task §8).
4. Install finds openconnect through the `PATH` `sudo` passes; a sudoers `secure_path` without the Homebrew `bin` makes install refuse (exit 2, "not found on PATH"). — **new, needs §8 row.**
5. `verify()` checks the file and its parent directory only, not `/Library` or `/` above it (both root-owned on a stock macOS). — **new, needs §8 row.**
6. Task 025 will swap `--script=` for its wrapper; this builder pins the vpnc-script only.
7. `helper-install.sh` runs `cp`, `chmod`, `mv`, `plutil`, `launchctl` etc. through the caller's `PATH` while root (002 behaviour, not changed here; a user-writable `PATH` entry before `/bin` could shadow them). Flagged for the orchestrator as a follow-up Bug candidate. — **new, needs §8 row.**
8. The install's `--version` check runs the staged copy as root (same trust as the Helper running it later).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `crates/helper/src/lib.rs:4` | ``…(`Hello`, then `Ping`). It never spawns a process.`` | ``…(`Hello`, then `Ping`). It spawns one program: the pinned openconnect copy with `--version`, inside [`verify`], after its file checks pass.`` |
| `crates/core/src/lib.rs:3-6` | ``…the redaction types ([`redact`]) and the Profile model with its `profiles.toml` store ([`profile`], the store on Unix).`` | ``…the redaction types ([`redact`]), the Profile model with its `profiles.toml` store ([`profile`], the store on Unix) and the openconnect argument builder, pinned paths, version rule and pin rule ([`openconnect`]).`` |
| `crates/core/Cargo.toml:3` | `…redaction types and the Profile model and store"` | `…redaction types, the Profile model and store, and the openconnect argument builder"` |
| `Makefile:142` (help) | `…then install it as a root LaunchDaemon with sudo …` | `…then copy Homebrew's openconnect (v9.x) and vpnc-script and install it as a root LaunchDaemon with sudo …` |
| `Makefile:148` (help) | `remove its binary, plist and socket directory` | `remove its binary, plist, openconnect and vpnc-script copies and socket directory` |
| `README.md:61` | `# boots the job out, removes the binary, the plist and the socket directory` | `# boots the job out, removes the binary, the plist, the openconnect and vpnc-script copies and the socket directory` |
| `README.md:66-72` (table) | three rows | add rows `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.openconnect` (copy of the `openconnect` on your `PATH`, v9.x) and `….vpnc-script` (from `<Homebrew>/etc/vpnc/vpnc-script`), both root:wheel 0755; sentence: install refuses (exit 2) when openconnect is missing, not v9.x, or its vpnc-script is missing; re-run after `brew upgrade openconnect`. |
| `packaging/helper-install.sh:1-26` (header) | Paths list of three; exit 2 list | add the two pinned paths, the source resolution (`command -v openconnect` → real file; `<prefix>/etc/vpnc/vpnc-script`), exit 2 for missing / not v9.x / slow `--version` / missing vpnc-script. |
| `docs/01-technical-specs/07-coding-standards/app.md` _Privileged helper and IPC_ (after "never a path, a program or free-form arguments from the app.") | — | add: ``The Helper runs openconnect only from the root-owned copies under `/Library/PrivilegedHelperTools/<bundle id>.{openconnect,vpnc-script}` (`make helper-install` makes them), through the `helper::Verified` handle `helper::verify()` returns, with argv from `ocui_core::openconnect::args::build`.`` |
| task doc §2 install bullet (orchestrator edits) | ``resolve `command -v openconnect` (Homebrew, `/opt/homebrew` or `/usr/local`) to its real file, copy it and `etc/vpnc/vpnc-script` to the pinned paths`` | ``resolve `command -v openconnect` (Homebrew, `/opt/homebrew` or `/usr/local`) to its real file, copy it and `<prefix>/etc/vpnc/vpnc-script` (prefix = the parent of the `bin` directory holding the `PATH` hit), staged in a private temp dir and version-checked there, to the pinned paths`` |
| task doc AC8 (orchestrator edits) | `refuses (exit 2) when openconnect is missing or not v9.x` | `refuses (exit 2) when openconnect is missing, not v9.x, its --version takes over 5 s, or its vpnc-script is missing` |
| task doc §8 Known limits (orchestrator edits) | items 1–3 | add items 4, 5, 7 from _Known limits_ above. |

## Step-by-Step Instructions

1. `crates/test-support/src/lib.rs`: add `OPENCONNECT_VERSION_SHAPES` (T8 rows) with a doc line.
2. `crates/core/src/openconnect/{mod,paths,version,pin,args}.rs` + `lib.rs` `pub mod openconnect;`: write T7, T8, T9, T1–T6 first (red), then the code (green).
3. `crates/helper/src/platform/openconnect.rs`, `platform/mod.rs` (`pub mod openconnect;`), `lib.rs` re-export + doc fix + T17 doctest: write T10–T16 first, then `verify`, `verify_with`, `run_version`, `Verified`, `VerifyError`.
4. `crates/helper/tests/install_script.rs`: fake-Homebrew helper in `Env::new()` (`PATH=<stubs>:<tmp>/brew/bin:/usr/bin:/bin:/usr/sbin:/sbin`, `TMPDIR=<tmp>/t`); write T18–T23, update T24 expectations (red), then `packaging/helper-install.sh` (green).
5. Doc fixes (Makefile help, README, app.md, script header, crate docs).
6. Run (quick): `make tools-up`, then one `make x CMD="cargo fmt --check && cargo clippy -p ocui-core -p helper -p ocui-test-support --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core -p helper -E 'test(/openconnect/) | binary(install_script)' && cargo test --doc -p helper"`.
7. Claims scan, class sweep, round log, commit, push.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1, G2, G3 each have threat line, closed allow-list, default branch; refusals: `PinReason` variants / `VerifyError` variants (T9–T16), install exit 2 + exact messages (T20). |
| 2 Kinds | pass | `FileKind` closed {Regular, Directory, Symlink, Other}; unlisted (fifo, socket, device) → `Other` → `NotRegular` (T12). `AuthInput` closed {Password, Cookie} (008/013 widen it, `#[non_exhaustive]`). Protocol: 001's closed enum, 7 kinds (T2). Version shapes: closed rule, all §8 kinds (v10, extra lines, localized) in T8. |
| 3 Locks | N/A — no lock; no shared row. |
| 4 Tests | pass | AC1→T1, AC2→T3, AC3→T2, AC4→T4, AC5→T5/T7, AC6→T9–T16, AC7→T17, AC8→T18–T20; §8 rows → T1, T6, T5, T8, T22, Known limits; §8b G1→T6/T3, G2→T11/T14/T15; §9b→T24/T19/T16; §13 lines 1–10 → T1, T2, T3, T6, T11, T13–T15, T18/T19, T20, T26, T27; §11 → T28. |
| 5 Known limits | pass (needs orchestrator §8 edit) | Uncovered: dylibs (1), grandparent dirs (5), secure_path (4), `PATH`-resolved tools under root (7), 025 wrapper (6), root version run at install (8); each listed above; items 4, 5, 7 are Doc fixes rows for §8. |
| 6 Siblings | pass | `grep -rn "Command::new\|process::Command" crates/*/src` → no hit today (only `platform/openconnect.rs` after this task); `grep -rn "PrivilegedHelperTools" .` → only `helper-install.sh`, README, tests; each a _Siblings_ row. |
| 7 Doc fixes | pass | Searches: `grep -rn -E "never spawns|spawns no|PrivilegedHelperTools|exactly three|binary, plist and socket|openconnect path|vpnc-script|argument builder"` over `*.md *.rs *.sh Makefile` → `helper/src/lib.rs:4`, `Makefile:148`, `README.md:61,70`, `helper-install.sh:10`, core lib doc / Cargo description (argument builder missing); requirements gap 7 already "Resolved" (no change); 006/008/013 task docs use `verify()`, `Verified`, `AuthInput::{Password, Cookie}` — names match. |
| 8 Outbound order | pass | see _Outbound order_: checks before the one run; install checks before any write. |
| 9 Stale text | pass | no "open decision", round 1 only, Rust idioms only; no contract (project has none). |
