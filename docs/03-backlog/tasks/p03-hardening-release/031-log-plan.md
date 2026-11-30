# 031 — development plan

run: quick · round 1 · mode: build · plan review: yes

Probed on this Mac (arm64, macOS 26.5) before writing, nothing committed:

- Homebrew openconnect 9.21 is installed. `otool -L` of its binary: 7 non-system dylibs given as
  `/opt/homebrew/opt/<formula>/lib/…` and `Cellar/openconnect/9.21/lib/libopenconnect.5.dylib`;
  system ones are `/usr/lib/…` and `/System/Library/Frameworks/…`. Every Homebrew Mach-O has
  `minos 26.0` (the bottle's OS). `<brew>/etc/vpnc/vpnc-script` is a regular file outside `Cellar`
  (installed by the openconnect formula). `brew info --json=v2 gnutls | plutil -extract
  formulae.0.license raw -o - -- -` prints `LGPL-2.1-or-later AND GPL-3.0-only`.
- A temp `T.app` with `Contents/Helpers/openconnect/{bin,lib,etc}` (a `cc` main linked to a
  `cc -dynamiclib` lib, rewritten with `install_name_tool` to `@loader_path/../lib/…`, a `#!`
  script), each file signed alone with `--options runtime --sign - -i <id>`, then the app:
  `codesign --verify --strict --deep` passes and lists the script as `--validated`. The script's
  signature lives in xattrs (`com.apple.cs.CodeDirectory`, `…CodeRequirements`,
  `…CodeSignature`); `cp -c` (clonefile, what Rust's `fs::copy` uses first on macOS) keeps them
  and `codesign -v -R='identifier "<id>"'` passes on the clone.
- The same ad-hoc **hardened-runtime** binary aborts in dyld: library validation refuses the
  ad-hoc dylib ("mapping process and mapped file (non-platform) have different Team IDs"). Only
  a team-signed openconnect can load its bundled dylibs under the hardened runtime (D9).
- `sandbox-exec -p '(version 1)(allow default)(deny file-read* (subpath "/opt/homebrew"))' /bin/ls
  /opt/homebrew` → `Operation not permitted`: a test can hide Homebrew from one process.
- `docs/01-technical-specs/01-architecture/decisions/0004-*.md` is already taken (egui fonts
  licence); the next free ADR number is **0012** (Doc fixes).

## Decisions for the plan reviewer

| id  | decision | why | rejected |
| --- | --- | --- | --- |
| D1  | **Stage, then verify, then run the staged copy.** A release Helper copies the bundled files from `<app>/Contents/Helpers/openconnect/{bin,lib,etc}` into the root-owned stage `/Library/PrivilegedHelperTools/<bundle id>.openconnect.d/{bin,lib,etc}` (removed and re-created on every verify), sets owner root, mode 0755, no ACL, checks each staged file with `SecStaticCode` against its team requirement, then 005's pin rule, then `--version` from the stage, and spawns openconnect from the stage. The source is the app bundle (as §2 says); what runs is the checked root-owned copy (deviation from §2's "paths point inside the app bundle": Doc fixes row 1). | (a) The bundle is user-writable: checking files in place and then exec'ing them is a check-then-use race (swap the file after the check), the exact reason `clippy.toml` bans `SecStaticCode::from_path`. A copy under a root-only directory can't be swapped after the check. (b) openconnect runs `--script=` through `/bin/sh -c`, and the vpnc-wrapper refuses a `$0` outside `A-Z a-z 0-9 / . _ -`: `/Applications/OpenConnect UI.app/…` has a space, and a renamed app could hold shell syntax. The stage path is a constant in that charset. (c) dyld loads `@loader_path/../lib/*` from the stage, so the dylibs are the checked copies too. | Checking in place (race, `/bin/sh -c` space); copying to a per-run unique dir (cleanup of old dirs; one Tunnel at a time already makes one fixed dir safe, D7). |
| D2  | **Exact identifier per file (closed map)**, all under the prefix `<bundle id>.openconnect`: `bin/openconnect` → `<id>.openconnect`; `etc/vpnc-script` → `<id>.openconnect.vpnc-script`; `etc/vpnc-wrapper` → `<id>.openconnect.vpnc-wrapper`; `lib/<name>.dylib` → `<id>.openconnect.lib.<name>` (`<name>` = the file name without `.dylib`). `sign.sh` passes `--identifier` from this map; the Helper requires the one identifier of each file's role. | A prefix-only rule lets one of our signed files stand in for another (the wrapper copied over the vpnc-script, one dylib over another). | Prefix match (§2 text says "identifier prefix": the exact map is stricter and inside it; Doc fixes row 2). |
| D3  | Requirement (core, built from `TeamId` + constants only): `anchor apple generic and certificate leaf[subject.OU] = "<team>" and identifier "<role id>"`. Flags: `kSecCSStrictValidate \| kSecCSCheckNestedCode \| kSecCSCheckAllArchitectures`. | Same anchor/OU shape as 030's peer requirement (030 Known limit 8 applies); §2 names `kSecCSCheckNestedCode`. | `kSecCSRestrictSidebandData` (it refuses the scripts' xattr signatures). |
| D4  | `--script=` comes from a closed enum `ocui_core::openconnect::ScriptPin { Installed, Staged }`, each a `&'static str` constant (`paths::VPNC_WRAPPER`, `paths::STAGED_VPNC_WRAPPER`). `args::build_for(script, fields, auth, resolve)`; `build` / `build_with_resolve` keep `ScriptPin::Installed` (dev unchanged). `Verified` carries its `ScriptPin`; `start.rs` and `probe.rs` pass `verified.script()`. | No runtime path reaches argv (guard rule 1, by construction). | A `PathBuf` in argv. |
| D5  | Build policy dispatch: `verify()` matches `ocui_core::ipc::BUILD_SIGNATURE_POLICY` (030's compile-time `const`): `DevBuild` → 005's installed-copy check, byte-for-byte today's code path; `Enforced(team)` → the bundled path (D1). No flag or env picks it. | AC7 by construction; same const as 030. | A cargo feature (`--all-features` runs in lint). |
| D6  | Every bundled-path failure → `UnavailableReason::SignatureInvalid` (new variant). `VerifyError` gains `Signature { file: BundledFile, failure: SignatureFailure }` and `Bundle(BundleReason)`. `BundledFile` (closed): `Openconnect`, `VpncScript`, `VpncWrapper`, `Lib` (labels `openconnect`, `vpnc_script`, `vpnc_wrapper`, `lib`). `BundleReason` (closed): `NotInApp`, `Missing`, `Symlink`, `NotRegular`, `NotDirectory`, `BadName`, `TooMany`, `TooLarge`, `Stage` (an I/O error while staging), `Timeout`, `Busy`; labels `bundle_<snake>`. Log: one `warn event="openconnect_refused" file=<label> reason=<label>` (signature kinds `signature_<SignatureFailure::kind()>`), never a path or name. The staged copy's 005 pin check and `--version` keep their existing `Pin` / `Version*` reasons. | §2 "Any failure → `OpenconnectUnavailable { reason: SignatureInvalid }`, nothing run". | One reason per kind on the wire (§4c names one new reason). |
| D7  | Stage + signature checks run on the `spawn_blocking` thread `verify()` already uses, inside a worker thread with a **5 s** deadline (`BUNDLE_CHECK_DEADLINE`) and **one permit** (a `static` `Mutex<()>` taken with `try_lock` and moved into the worker): a verify that finds the permit held → `Bundle(Busy)` at once; a worker past 5 s → `Bundle(Timeout)` (the worker keeps the permit until its Security call returns, so no second stage writes the dir meanwhile). `--version` keeps its own 5 s. `verify()` runs only from `Idle` (the Tunnel state machine refuses `Connect`/`Probe` elsewhere), so no openconnect child runs from the stage while it is re-created. | §4c "bounded at 5 s"; the Security calls block and can't be cancelled (030 D3 pattern). | Unbounded; a per-verify dir. |
| D8  | **Copy step** `packaging/bundle-openconnect.sh <app> [--prefix <dir>]` (bash, macOS tools only): openconnect source = 005's closed rule (`command -v openconnect` is exactly `<prefix>/opt/homebrew/bin/openconnect` or `<prefix>/usr/local/bin/openconnect`, resolving to a regular executable under `<brew>/Cellar/openconnect/<ver>/`); none on `PATH` → notice `bundle-openconnect: skipped: no Homebrew openconnect (brew install openconnect); this bundle has no openconnect`, exit 0, no `Contents/Helpers/openconnect`; a hit that is not that Homebrew shape → exit 1. Load graph: `otool -arch all -l` per Mach-O, parsed by `lib.sh load_commands` into `<cmd>\|<value>` lines; load-command kinds are a **closed list** (Guard G2). Dependency path kinds (closed): `/usr/lib/<…>` or `/System/<…>` with no `.`/`..` component → system (kept); `@rpath/<leaf>` → each `LC_RPATH` of that file in order (`@loader_path`/`@executable_path` substituted), first existing file wins, none → exit 1 `rpath target missing`; `@loader_path/<…>`, `@executable_path/<…>` → substituted; absolute non-system → must `realpath` into `<brew>/Cellar/<formula>/<version>/` else exit 1 `load path outside Homebrew`; anything else → exit 1. Each dependency is copied (by realpath) to `lib/<leaf>`; a leaf outside `[A-Za-z0-9._-]{1,64}` ending `.dylib`, or two sources with one leaf → exit 1. Rewrite: `install_name_tool -change <old> @loader_path/../lib/<leaf>` (binary) / `@loader_path/<leaf>` (dylibs), `-id @loader_path/<leaf>`, `-delete_rpath` each `LC_RPATH`. Then `codesign --force --sign - --timestamp=none -i <D2 id>` each file (no runtime: D9). Post-check `lib.sh check_load_graph <dir>` (G1); any failure removes `Contents/Helpers/openconnect` and exits 1. | §2; the Cellar rule both closes the source set and gives the formula + version for `THIRD-PARTY.md`. | `dylibbundler` (a new host tool); copying any absolute path (`/tmp/x.dylib` would be bundled). |
| D9  | Signatures: `bundle-openconnect.sh` signs ad-hoc **without** the hardened runtime (so `make bundle`'s copy runs: the probe above); `sign.sh` re-signs each with `--options runtime` and its D2 identifier (release and `release-adhoc`). A `release-adhoc` openconnect therefore can't load its ad-hoc dylibs (library validation) — harmless: an ad-hoc build is a dev build (team-id `none`, 030 item 14), whose Helper never runs the bundled copy (D5). | Probe above; AC2 (signing walk + `--deep` verify) holds for both. | `disable-library-validation` on openconnect (needs an ADR, weakens release). |
| D10 | `THIRD-PARTY.md` is generated into `Contents/Resources/THIRD-PARTY.md`: the committed header `packaging/third-party-header.md` (what is bundled, LGPL relinking note, the written source offer, the link to ADR 0012), then one table row per bundled file: `` \| `<rel path>` \| <component> \| <version> \| <licence> \| <source URL> \| ``. Dylibs and the binary: formula and version from the Cellar realpath, licence and `urls.stable.url` from `<brew>/bin/brew info --json=v2 <formula>` read with `plutil -extract` (empty or `null` licence → exit 1). `etc/vpnc-script`: component `vpnc-script (openconnect formula)`, version = the openconnect version, licence `GPL-2.0-or-later`, source `https://gitlab.com/openconnect/vpnc-scripts` (fixed row). `etc/vpnc-wrapper`: `vpnc-wrapper (this app)`, the app version, `MIT`. | §2 "generated by the copy step from Homebrew's metadata"; a committed repo-root file would go stale at every `brew upgrade`. | A committed `THIRD-PARTY.md`. |
| D11 | `check-bundle.sh`: the universal-archs / `minos 13.0` rule skips files under `Contents/Helpers/openconnect/` only (closed: that one subtree). `check-release.sh` item 15 (in `check_app`, so the `--app` precheck runs it; both modes): the bundled openconnect exists; `check_load_graph` passes on it; each file's `Identifier=` is its D2 id; `THIRD-PARTY.md` exists, holds the source-offer heading and the ADR 0012 link, and has a row for every file under `bin/`, `lib/`, `etc/`; a warning (not a failure) `check-release: warning: bundled openconnect archs <a> differ from the Agent's <b>` and `… minos <m> is above 13.0`. | AC5, §9b (017). | Failing on the arch mismatch (Known limit 1 makes it the normal case). |
| D12 | Debug-only Helper flags (compiled out of release, like `--test-openconnect-dir`): `--test-bundled-app <absolute app dir>` with the required `--test-stage-dir <absolute dir>` (conflicts with `--test-openconnect-dir`): the bundled path with that app, that stage, the Helper's euid as owner and the **identifier-only** requirement `identifier "<role id>"` (ad-hoc-signed test files can meet it; no local cert can meet `anchor apple generic`). | §8b says "each refused through the full app"; Known limit 2. | No binary-level test. |
| D13 | ADR **0012** `0012-bundle-lgpl-openconnect.md` (0004 is taken), 3 sentences, records the spec follow-up (§Users and scope / NFR-PLAT-002 → "bundles openconnect for release builds" in the spec's next version). | §2; AGENTS.md ADR size. | — |
| D14 | `make bundle-openconnect` = the script on the existing `target/release/bundle/OpenConnect UI.app`, then the app's ad-hoc re-seal and `check-bundle.sh`; `bundle.sh` calls the script before its own ad-hoc signatures. | §2 "part of `make bundle`". | — |

## Architecture & Design

### Files and items

| file | change |
| --- | --- |
| `crates/core/src/openconnect/bundled.rs` (new) + `bundled_tests.rs` | OS-neutral: `app_root_of(exe: &Path) -> Result<&Path, BundleReason>` (absolute, no `.`/`..`, ends `<root>.app/Contents/MacOS/helper`); `BundledRole { Openconnect, VpncScript, VpncWrapper, Lib(LibName) }`; `LibName::parse` (`[A-Za-z0-9._-]`, 7..=64 bytes, ends `.dylib`, not starting `.`); `identifier(role) -> String` (D2); `static_requirement(team, role)` and `#[cfg(any(test, debug_assertions))] identifier_requirement(role)` (D3, D12); `BundledFile`, `BundleReason` (+ `as_str`); `SOURCE_DIR = "Contents/Helpers/openconnect"`; `MAX_LIBS = 64`; `MAX_BUNDLED_FILE = 64 MiB`; `BUNDLE_CHECK_DEADLINE = 5 s`. |
| `crates/core/src/openconnect/paths.rs` | `STAGE_DIR` = `/Library/PrivilegedHelperTools/<id>.openconnect.d`, `STAGED_OPENCONNECT` (`…/bin/openconnect`), `STAGED_VPNC_SCRIPT` (`…/etc/vpnc-script`), `STAGED_VPNC_WRAPPER` (`…/etc/vpnc-wrapper`). |
| `crates/core/src/openconnect/args.rs` | `ScriptPin` (D4), `build_for`; `build`/`build_with_resolve` delegate with `Installed`. |
| `crates/core/src/ipc/tunnel.rs`, `message.rs` tests | `UnavailableReason::SignatureInvalid`. |
| `crates/helper/src/platform/codesign.rs` | `StaticVerifier` trait `fn check(&self, path: &Path, role: &BundledRole) -> Result<(), SignatureFailure>`; `SecStaticVerifier { team }` / `::identifier_only()` (debug/test); one fn `check_static(path, requirement)` with `#[expect(clippy::disallowed_methods, reason = "task 031: a root-owned staged copy in a root-only directory; nothing can swap it after the check")]`. |
| `crates/helper/src/platform/bundled.rs` (new) + `bundled_tests.rs` | `verify_bundled(team)` (production: `current_exe` → `app_root_of`, `STAGE_DIR`, owner 0); `verify_bundled_with(app, stage, owner, verifier, deadline, #[cfg(test)] hook)`: permit → source checks (lstat; dirs not symlinks; `lib/` entries: regular files with a `LibName`, ≤ `MAX_LIBS`, each ≤ `MAX_BUNDLED_FILE`) → stage (remove, `create_dir` 0755 ×4, `fs::copy`, `lchown`, `chmod 0755`, `exacl::setfacl(&[])`) → `StaticVerifier::check` per staged file → returns the stage paths for 005's pin check and `--version`. |
| `crates/helper/src/platform/openconnect.rs` | `verify()` dispatch (D5) through `verify_for(policy, installed, bundled)` (pure, tested); `Verified` gains `script: ScriptPin` + `script()`; `VerifyError` gains D6 variants (`file()`/`reason()` extended); shared tail `pin_and_version(pins, owner, deadline, script)`. |
| `crates/helper/src/tunnel/start.rs`, `probe.rs` | `reason_of` (exhaustive) maps D6 variants → `SignatureInvalid`; `args::build_for(verified.script(), …)`. |
| `crates/helper/src/cli.rs`, `lib.rs` | D12 flags (`#[cfg(debug_assertions)]`), wiring like `--test-openconnect-dir`. |
| `packaging/bundle-openconnect.sh` (new), `packaging/third-party-header.md` (new) | D8, D10. |
| `packaging/lib.sh` | `load_commands <file>` (otool text → `<cmd>\|<value>`), `classify_load <cmd> <value>` (G2), `check_load_graph <dir>` (G1), `bundled_identifier <bundle id> <rel>` (D2 map; exit 1 for an unknown rel). |
| `packaging/bundle.sh`, `sign.sh`, `check-bundle.sh`, `check-release.sh`, `Makefile` | D14, D9 (identifier map + default refuse under the subtree), D11. |
| `docs/…/decisions/0012-bundle-lgpl-openconnect.md` (new), `decisions/README.md` | D13. |
| `crates/agent/tests/bundle_openconnect.rs` (new), `support/packaging.rs` (fake Homebrew prefix builder) | packaging tests. |
| `crates/helper/tests/bundled_e2e.rs` (new) | binary-level §8b table (D12). |

### Core vs platform, threads, IPC

- Core (any OS, unit-tested): path shape, names, identifiers, requirement text, constants,
  `ScriptPin`, argv, the wire reason. Platform (`helper/src/platform/`): `current_exe`, file
  copies, `lchown`/`chmod`/ACL, `SecStaticCode`.
- Thread: the Tunnel task's existing `spawn_blocking` (start and probe) → worker thread (D7,
  5 s) for stage + signatures → back on the blocking thread for the pin check and `--version`.
- IPC: unchanged except the new `UnavailableReason::SignatureInvalid` value in the existing
  `Refused { OpenconnectUnavailable { reason } }` reply (Agent and Helper ship together).

### Release verify order (every `Connect` and `ProbeFingerprint` from `Idle`)

1. permit (`Busy`) → 2. `app_root_of(current_exe)` (`NotInApp`) → 3. source lstat checks →
4. remove + re-create stage, copy, own/mode/ACL (`Stage`) → 5. `SecStaticCode` per staged file
(`Signature`) → 6. 005 pin check of the three staged paths (owner 0) → 7. `--version` of the
staged binary (5 s, `env_clear` + `PATH=/usr/bin:/bin`) → 8. `Verified { STAGED_*, Staged }`.
Nothing is spawned before 8; steps 2–5 are under the 5 s deadline.

## Guards

| id | guard | mechanism | invariant | threat line | closed allow-list (passes) | default branch |
| --- | --- | --- | --- | --- | --- | --- |
| G1 | What the release Helper runs | Stage into a root-only dir, then `SecStaticCodeCheckValidity` per staged file (the Security framework's own parser), then 005's pin rule; `Verified` is the only spawn input and its paths are constants. | A release Helper spawns openconnect only from staged copies each of which met its role's team requirement after the copy. | Protects against: a user process editing, replacing or symlinking files in the user-writable bundle to get code run as root, and swapping them after the check. Not against: an older signed release's files (downgrade, Known limit 5); Homebrew data files the libraries read by compiled-in path (Known limit 6). | Staged files: `bin/openconnect`, `etc/vpnc-script`, `etc/vpnc-wrapper`, and each `lib/<LibName>` regular file, each meeting `static_requirement(team, role)`. | Any other source shape (symlink, dir, FIFO, bad name, 65th lib, over 64 MiB, missing) → `Bundle(..)`; any check status other than success → `Signature{..}` (`classify_check_status` default `Invalid`); both → `SignatureInvalid`, nothing spawned. Test with a construct defined in the test: a `lib/` entry the test creates as a Unix socket (T12) and a verifier the test defines that returns an unlisted status (T11). |
| G2 | Load-command kinds (copy step + check-release) | `otool -l` machine output parsed per `Load command` block (`cmd` field), as `check-bundle.sh` already does. | Every load command of every bundled Mach-O is a known kind; path-carrying kinds are classified by G1-copy rules. | Protects against a load path the rewrite didn't see (e.g. `LC_DYLD_ENVIRONMENT`, an unknown future kind). Not against code that `dlopen`s by path at runtime (Known limit 6). | `LC_SEGMENT`, `LC_SEGMENT_64`, `LC_SYMTAB`, `LC_DYSYMTAB`, `LC_DYLD_INFO`, `LC_DYLD_INFO_ONLY`, `LC_DYLD_CHAINED_FIXUPS`, `LC_DYLD_EXPORTS_TRIE`, `LC_LOAD_DYLINKER` (value exactly `/usr/lib/dyld`), `LC_UUID`, `LC_BUILD_VERSION`, `LC_VERSION_MIN_MACOSX`, `LC_SOURCE_VERSION`, `LC_MAIN`, `LC_FUNCTION_STARTS`, `LC_DATA_IN_CODE`, `LC_CODE_SIGNATURE`, `LC_SEGMENT_SPLIT_INFO`, `LC_LINKER_OPTION`, `LC_NOTE`, `LC_ATOM_INFO`, `LC_DYLIB_CODE_SIGN_DRS`; path kinds `LC_ID_DYLIB`, `LC_LOAD_DYLIB`, `LC_LOAD_WEAK_DYLIB`, `LC_REEXPORT_DYLIB`, `LC_LOAD_UPWARD_DYLIB`, `LC_LAZY_LOAD_DYLIB`; `LC_RPATH` before the rewrite only. | Any other `cmd` → refused, naming the kind (`classify_load` `*)` arm). Test: canned otool text with `cmd LC_TEST_031_UNKNOWN` (T33). |
| G1-copy | Load-path kinds (copy step) | D8 classification in `classify_load`. | After `bundle-openconnect.sh`, every path-kind value is system (`/usr/lib/…`, `/System/…`, no `.`/`..`) or `@loader_path/<leaf>` / `@loader_path/../lib/<leaf>` naming an existing file in `lib/`; no `LC_RPATH`. | Protects against a bundled file still loading from Homebrew or `/tmp`. | The kinds in D8. | Any other value → exit 1 and the subtree removed (T32 with `/tmp/…`, T33 with a relative path the test writes). |
| G3 | `--script=` | `ScriptPin` enum of two constants (D4). | argv's script token is one of two constants. | Shell syntax or a space in `--script=`. | `Installed`, `Staged`. | No other value can be built (compile-time). |
| G4 | Identifiers at sign time | `sign.sh` map + `lib.sh bundled_identifier`. | Each code file under the subtree is signed with its D2 id. | A file in the subtree signed with a default id, or an unexpected file signed at all. | The four role shapes. | Any other code file under `Contents/Helpers/openconnect/` → `sign.sh` exit 1 before signing (T39). |

## Test Table

All `planned`. Packaging tests live in `crates/agent/tests/` (they use `support/packaging.rs`).

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| AC1, §13-1, §8 rpath | T30 `bundle_openconnect::bundles_load_graph_inside` (fake prefix: `cc` openconnect → `liba` by absolute `opt/` path → `libb` by `@rpath` + `LC_RPATH`, weak + reexport libs) | red: no script. green: exit 0; files = `bin/openconnect`, `lib/{liba.1,libb.1,libw.1,libr.1}.dylib`, `etc/vpnc-script`, `etc/vpnc-wrapper` (bytes = `packaging/vpnc-wrapper.sh`); every `load_commands` path value is system or `@loader_path/…` existing in `lib/`; zero `LC_RPATH`; each file `codesign -v` with its D2 id | planned |
| §8 rpath missing | T31 `rpath_target_missing_fails` | exit 1, stderr `rpath target missing: @rpath/libb.1.dylib`, no `Contents/Helpers/openconnect` | planned |
| AC1 planted path, §8b `/tmp` | T32 `outside_path_fails` (a) dep `/tmp/<unique>/libevil.dylib` (exists) → exit 1 `load path outside Homebrew`; (b) `check_load_graph` on a bundled tree whose dylib the test rewrites to `/tmp/…` → exit 1 naming file + path | both exit 1, subtree removed in (a) | planned |
| G2, G1-copy default | T33 `load_kinds_closed` | `LC_DYLD_ENVIRONMENT` fixture (`-Wl,-dyld_env,X=1`) → exit 1; canned `cmd LC_TEST_031_UNKNOWN` → `classify_load` exit 1; relative `libx.dylib` value → exit 1; `LC_LOAD_DYLINKER /tmp/dyld` → exit 1; each listed kind passes | planned |
| D8 names | T34 `leaf_rules` | two deps with one leaf → exit 1; leaf `lib x.dylib` → exit 1; 64-char leaf passes, 65 refused | planned |
| D8 skip / §9b 002 | T35 `no_homebrew_skips` | `PATH` without openconnect → exit 0, notice line exact, no subtree; `openconnect` at `<tmp>/bin` (not Homebrew shape) → exit 1 | planned |
| §8 upgrade | T36 `homebrew_upgrade_rebundles` | bundle with `liba 1.0`, re-point `opt/liba` to `Cellar/liba/1.1`, bundle again → `lib/liba.1.dylib` bytes = 1.1 build, `THIRD-PARTY.md` row `1.1`, no `1.0`; a stale `lib/old.dylib` from run 1 gone | planned |
| AC5, §13-5 | T37 `third_party_generated` | rows for every file with formula, version, licence, URL from the stub `brew` JSON; vpnc-script and vpnc-wrapper fixed rows; header has `## Source offer` and the ADR 0012 link; stub returning `"license": null` → exit 1 | planned |
| AC5 check, §9b 017 | T38 `check_release_item_15` (table) | intact fixture → `check-release: ok`; one `lib` row deleted → `check-release: 15 THIRD-PARTY.md has no entry for lib/liba.1.dylib`; no subtree → `15 no bundled openconnect`; wrong identifier on `lib/liba.1.dylib` → `15 …identifier`; `/tmp` load path → `15 …`; archs differ → warning line, exit 0; minos 14.0 → warning line, exit 0 | planned |
| AC2, §13-2, G4 | T39 `sign_covers_bundled` | `sign.sh --adhoc` on a fixture with the subtree: each file has runtime flag `0x10000` and its D2 id; `codesign --verify --strict --deep` passes; an extra `bin/other` Mach-O → exit 1 before any `codesign` call (stub records none) | planned |
| D11 | T40 `check_bundle_exempts_subtree_only` | host-arch `minos 14` Mach-O under the subtree → `check-bundle.sh` passes; the same file at `Contents/Helpers/tool` → fails | planned |
| AC4, §13-4 | T41 `bundled_runs_without_homebrew` (fixture): bundle from the fake prefix, `rm -rf` the prefix, run `bin/openconnect --version` with `env -i PATH=/usr/bin:/bin DYLD_INSERT_LIBRARIES=<tmp>/x.dylib DYLD_LIBRARY_PATH=<prefix lib>` | exit 0, first line `OpenConnect version v9.21` | planned |
| AC4 real | T42 `real_homebrew_bundle_runs_hidden` | real Homebrew: bundle into a temp app; `sandbox-exec` denying `file-read*` of `/opt/homebrew` and `/usr/local`, `env -i PATH=/usr/bin:/bin` → exit 0, first line `OpenConnect version v9.<n>`; `load_commands` show no `/opt/homebrew`. Without Homebrew openconnect: prints `skipped: no Homebrew openconnect` (the round log then lists it under _Not run_) | planned |
| AC6, §13-5 | T43 `adr_0012_linked` | `decisions/0012-bundle-lgpl-openconnect.md` exists; `third-party-header.md` links it; `decisions/README.md` lists it | planned |
| D14 | T44 `make_targets` (`scripts/tests/app-make.test.mjs`) | `bundle-openconnect` is a target and in `.PHONY`; `bundle.sh` run on fixture slices with stub `codesign` and a stub `bundle-openconnect.sh` (both recording to one call log) calls the script before its first `codesign` | planned |
| T core | T1 `app_root_of` table | `/Applications/OpenConnect UI.app/Contents/MacOS/helper` → `…/OpenConnect UI.app`; refused: relative, `..`, `.`, `/x.app/Contents/MacOS/agent`, `/x/Contents/MacOS/helper` (no `.app`), `/Contents/MacOS/helper`, `/x.app/Contents/MacOS/helper/` | planned |
| T core | T2 `lib_name` | `libgnutls.30.dylib`, `libp11-kit.0.dylib`, 64 bytes pass; 65, `.dylib`, `.x.dylib`, `a/b.dylib`, `libx.so`, `lib x.dylib`, `libx+.dylib`, `libé.dylib` refused | planned |
| D2 | T3 `identifiers` | exact strings for the 4 roles; all start `dev.ofsazib.openconnect-ui.openconnect`; pairwise distinct (no `LibName` yields the script/wrapper/binary id) | planned |
| D3 | T4 `static_requirement_text` + helper `requirement_parses` | exact text for team `ABCDE12345`; `SecRequirement` parses it for each role | planned |
| D1 | T5 `staged_paths` | exact constants; charset `[A-Za-z0-9/._-]`; `${0%vpnc-wrapper}vpnc-script` of `STAGED_VPNC_WRAPPER` = `STAGED_VPNC_SCRIPT`; under `PRIVILEGED_HELPER_TOOLS/<id>.` | planned |
| G3, AC7 | T6 `script_pin` | `build_for(Staged,…)` has exactly one `--script=<STAGED_VPNC_WRAPPER>`; existing `args` tests (`--script=<VPNC_WRAPPER>`) unchanged and green | planned |
| §4c IPC | T7 wire | `{"type":"Refused","error":{"OpenconnectUnavailable":{"reason":"SignatureInvalid"}}}` encode/decode; extra field refused; proptest generator includes it | planned |
| D6 | T8 `reason_of` table | every `Signature{file × kind}` and `Bundle(each)` → `SignatureInvalid`; encoded reply has no `/` | planned |
| G1 happy | T10 `bundled_verify_stages_and_passes` (fake verifier accepting) | `Verified` paths = stage paths, `script()` = `Staged`; staged bytes = source; owner = euid, mode 0755, no ACL; fake openconnect's `--version` marker written from the **stage** path | planned |
| §8b, AC3 table | T11 `fake_verifier_table` | for each role (binary, each of 2 libs, script, wrapper) × (`Unsigned`, `RequirementNotMet`, `Invalid{-67061}`, a test-defined status `-1031`) → `Signature{file}`; `--version` marker absent; log line = label + kind only | planned |
| G1 default | T12 `source_shapes_refused` table | not in app; subtree missing; subtree symlink; `bin/openconnect` symlink; `etc/vpnc-wrapper` symlink (§8b); `etc/vpnc-script` a dir; `lib/` entry symlink, subdir, Unix socket (test-made), name `evil`; 64 libs pass, 65 → `TooMany`; file over the cap (`MAX_BUNDLED_FILE` passed as a test parameter of 1 KiB) → `TooLarge`; each → its `BundleReason`, marker absent | planned |
| §8b real verifier, AC3 | T13 `real_verifier_shapes` (identifier-only requirement, files ad-hoc signed by the test with D2 ids) | intact → Ok; byte flipped in bin → `Invalid`; byte flipped in a dylib → `Invalid`; dylib replaced with a copy of `/bin/ls` (Apple-signed) → `RequirementNotMet`; dylib rewritten to load `/tmp/…` (signature broken) → `Invalid`, and re-signed ad-hoc with another id → `RequirementNotMet`; vpnc-script edited → `Invalid`; wrapper edited → `Invalid`; unsigned script → `Unsigned` | planned |
| §8b other team, Known limit 2 | T14 `real_verifier_team_requirement` | `SecStaticVerifier::new(TESTTEAM01)` on every intact ad-hoc file → `RequirementNotMet` (a bundle re-signed by anyone but the team) | planned |
| D1 race probe | T15 `source_swap_after_copy_is_not_run` | a `#[cfg(test)]` hook between copy and check rewrites every source file → result Ok and each staged file's bytes = the signed original; after Ok, editing the source leaves the stage unchanged | planned |
| D7 | T16 `deadline_and_permit` | gated fake verifier: verify A returns `Bundle(Timeout)` at a 200 ms test deadline; verify B while A's worker is gated → `Bundle(Busy)` at once (no copy made: stage mtime unchanged); gate released → verify C passes; `BUNDLE_CHECK_DEADLINE == 5 s` | planned |
| AC7, §13-6, §9b 005 | T17 `policy_dispatch` | `verify_for(DevBuild, …)` calls only the installed closure; `Enforced(team)` only the bundled one (call counters); all existing `openconnect_tests.rs` (005) tests unchanged and green | planned |
| §8 upgrade (Helper) | T18 `stage_is_rebuilt` | stage holding `lib/old.dylib` and a planted `lib -> /tmp` symlink → after verify the stage's `lib/` = the current source set; `/tmp` target untouched | planned |
| D1 | T19 `staged_attrs_reset` | source mode 0777 + an ACL entry → staged 0755, no ACL, owner = required owner; 005 pin check passes | planned |
| D1 | T20 `xattr_signature_survives_copy` | ad-hoc-signed script source → the staged copy passes the real identifier-only verifier | planned |
| §8b through the app (actor) | T21 `tunnel_refuses_signature_invalid` | Tunnel actor with the bundled verify over a fixture with a modified dylib: `Connect` → `Refused{OpenconnectUnavailable{SignatureInvalid}}`, fake spawn count 0, state `Disconnected`; `ProbeFingerprint` → same reason, count 0 | planned |
| D4 | T22 `tunnel_spawns_from_stage` | fake verifier OK → fake openconnect started from the stage path, argv has `--script=<STAGED_VPNC_WRAPPER>` once | planned |
| §8b through the binary | T23 `bundled_e2e::each_shape_refused` (D12 flags) | intact → `Connect` reaches the fake's connected state; table: byte flip bin, dylib → `/bin/ls` copy, dylib load path `/tmp`, vpnc-script edited, wrapper → symlink, all files re-signed with other ids → `Refused SignatureInvalid`, fake marker absent | planned |
| §8b `DYLD_INSERT_LIBRARIES` | T24 `dyld_env_cleared` | Helper started with `DYLD_INSERT_LIBRARIES` and `DYLD_LIBRARY_PATH` set: the fake's env dump for `--version` and for the Tunnel spawn holds no `DYLD_` key | planned |
| D12 | T25 `test_bundled_flags` | relative dir → exit 2; `--test-bundled-app` without `--test-stage-dir` → exit 2; with `--test-openconnect-dir` → exit 2; nothing bound | planned |
| §13 claims | claims list in the round log | every added absolute sentence cleared | planned |
| §11 QA | N/A — human QA with a Developer ID build (Known limit 2); recorded as a Doc fixes row | N/A — needs a team-signed release | N/A — human-run |
| Concurrency (general) | T16 (two overlapping verifies, gated) | as T16 | planned |
| Roles / deny by default | N/A — no new command or entry point; `Connect`/`Probe` keep 030's peer check | — | N/A — no new entry point |
| Validate at boundary | T12 (source shapes), T33 (otool input), T1/T2 (paths, names) | as listed | planned |
| No personal data in logs | T11 log assertion (labels only, no path/name) | as T11 | planned |
| Helper command set | N/A — no command added or changed; one reason value added (T7) | — | N/A — command set unchanged |
| VPN credentials | N/A — argv change is the `--script=` constant only; existing "no secret in argv" tests run on `build_for` too (T6 extends the loop) | — | planned (T6) |
| UI states | N/A — no menu or window change; the Agent shows today's "openconnect unavailable" for the new reason (its `FailKind` has no reason) | — | N/A — no UI change |

## Threat & Probe Matrix

| probe | expected | test |
| --- | --- | --- |
| Swap a bundled file between the copy and the signature check | stage unaffected; Ok only with signed bytes | T15 |
| Swap after Ok, before spawn | spawn reads the root-owned stage | T15 |
| Two verifies at once (hung Security call) | second → `Busy`; no interleaved stage | T16 |
| App path with a space / shell syntax | stage path constant; `--script=` constant | T5, T6 |
| `lib/` replaced by a symlink to `/tmp` dir | `Symlink`, nothing staged | T12 |
| Stage pre-planted symlink (`lib -> /tmp`) | removed, not followed | T18 |
| One signed file standing in for another (wrapper over vpnc-script) | `RequirementNotMet` (exact ids) | T13 |
| Apple-signed binary as a dylib | `RequirementNotMet` | T13 |
| Missing dylib (deleted) | `--version` fails in dyld (`VersionExit`); a same-named lib elsewhere is refused by library validation in a team build (Known limit 7) | T12 note + KL |
| Copied owner/ACL/mode leak into the stage | reset then 005 pin check | T19 |
| Dev build reaching the bundled path or vice versa | const dispatch | T17 |
| `DYLD_*` in Helper env | cleared for both runs | T24 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `tunnel/start.rs` (Connect) | runs openconnect | yes | T21, T22 |
| `tunnel/probe.rs` (ProbeFingerprint) | runs openconnect | yes | T21 |
| Agent SSO `platform::sso::PinnedLauncher` (020) | runs `/Library/PrivilegedHelperTools/<id>.openconnect` as the user | no — unchanged; in a release install with no `make helper-install` that path is absent, so SSO sign-in is unavailable | Known limit 8 + follow-up |
| `make helper-install` (005/025) | dev pinned copies | unchanged | T17 (existing tests) |
| `make it` (016) | dev Helper | unchanged (dev build) | N/A — dev build |
| `check-bundle.sh` (017) | universal/minos rule | changed (subtree exemption) | T40 |
| `sign.sh` (028/030) | identifier map | changed | T39 |
| `check-release.sh` items 9, 13 (028/030) | per-file runtime flag, identifiers | compatible: new ids are distinct from `<id>`/`<id>.cli` | T38, existing release_check tests (fixture gains the subtree) |
| 029 SMAppService (not merged) | Helper runs from `<app>/Contents/MacOS/helper` | designed for (`current_exe`) | Known limit 9 |
| 032 kill switch arm before verify | start order | unchanged | existing 032 tests |
| vpnc-wrapper `$0` rule (025) | stage path accepted | yes | T5 |

Searches: `grep -rn "verify()\|cfg.verify\|PinnedLauncher\|paths::OPENCONNECT\|VPNC_WRAPPER" crates/`
(hits: start.rs, probe.rs, agent `platform/sso.rs`, core `args.rs`/`paths.rs`/`sso.rs`);
`grep -rn "check-bundle\|walk_bundle\|identifier" packaging/`.

## Outbound order

N/A — no network call or job; all checks precede the one spawn (verify order 1–8).

## Known limits

1. (task §8 KL1) Homebrew installs one architecture: the bundled openconnect matches the build machine.
2. (task §8 KL2) Real signatures need a Developer ID; agents test with ad-hoc signatures, the
   identifier-only requirement (D12) and a test team id that ad-hoc files fail (T14).
3. (task §8 KL3) LGPL compliance relies on dynamic linking and the source offer staying accurate.
4. The bundled files keep Homebrew's `minos` (26.0 on this build host): the bundled openconnect
   runs only on macOS at or above the build host's version, below the app's 13.0;
   `check-release.sh` item 15 warns. Building from source (out of scope) or a build host on 13.0
   lifts it.
5. Downgrade: an older release's files, signed by the team with the same identifiers, pass the
   check (same as 030 Known limit 8).
6. The bundled libraries keep compiled-in Homebrew data paths (GnuTLS config and trust store,
   p11-kit module config, gettext locale dir). When Homebrew is present at runtime they read them;
   a module `dlopen`ed from there is refused by library validation in a team-signed release, a
   config file is not.
7. A deleted bundled dylib is caught by dyld at `--version` (`VersionExit`), not by the signature
   step; a same-named library dyld finds on its default fallback path is refused by library
   validation only in a team-signed build.
8. The Agent's SSO sign-in (020) still runs `/Library/PrivilegedHelperTools/<id>.openconnect`;
   a release install without `make helper-install` has no SSO sign-in until a follow-up points
   it at the Helper's stage or the bundle.
9. A team-id Helper not running from `<app>/Contents/MacOS/helper` (e.g. `make helper-install`
   before 029) refuses every connect with `SignatureInvalid` (`NotInApp`).
10. `release-adhoc`'s bundled openconnect can't run (library validation refuses ad-hoc dylibs
    under the hardened runtime, D9); no ad-hoc build's Helper uses it.
11. The signature check uses the default revocation behaviour; a slow revocation lookup counts
    against the 5 s bound and ends in `Timeout`.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| task doc :36-38 (§2) | "the pinned openconnect, vpnc-script and 025's wrapper paths point inside the app bundle (resolved from the Helper's own `BundleProgram` location). Before each run, verify with" | "the Helper copies the bundled openconnect, vpnc-script, 025's wrapper and every bundled dylib from the app bundle (resolved from the Helper's own `BundleProgram` location) into the root-owned `/Library/PrivilegedHelperTools/<bundle id>.openconnect.d/`, and runs only that copy. Before each run, verify the copy with" |
| task doc :39 (§2) | "identifier prefix `dev.ofsazib.openconnect-ui.openconnect`)" | "one exact identifier per file under the prefix `dev.ofsazib.openconnect-ui.openconnect`: `.openconnect`, `.openconnect.vpnc-script`, `.openconnect.vpnc-wrapper`, `.openconnect.lib.<name>`)" |
| task doc :43 (§2) | "`THIRD-PARTY.md`:" | "`THIRD-PARTY.md` (generated into `Contents/Resources/`):" |
| task doc :47 (§2) | "ADR 0004 (`docs/01-technical-specs/01-architecture/decisions/0004-bundle-lgpl-openconnect.md`)" | "ADR 0012 (`docs/01-technical-specs/01-architecture/decisions/0012-bundle-lgpl-openconnect.md`)" |
| task doc :64 (§4c) | "Stored data: none (the bundle is read-only at runtime)." | "Stored data: the root-owned stage `/Library/PrivilegedHelperTools/<bundle id>.openconnect.d/`, re-created from the bundle at each verify (no secrets)." |
| task doc :91 (AC) | "ADR 0004 exists" | "ADR 0012 exists" |
| task doc :99-104 (§8) | Known limits 1–3 | append plan Known limits 4–11 verbatim as 4–11 |
| task doc :136-138 (§11) | "Build a release (ad-hoc), `brew uninstall openconnect`, install the app with the Helper (029) → connect still works from the bundled copy. Edit the bundled vpnc-script → the next connect is refused with \"openconnect unavailable (signature)\"." | "Build a release signed with the Developer ID whose team id is in `[workspace.metadata.app] team-id` (an ad-hoc build is a dev build and uses 005's copy), `brew uninstall openconnect`, install the app with the Helper (029) → connect still works from the bundled copy. Edit the bundled vpnc-script → the next connect is refused with \"openconnect unavailable\" and the Helper log line `reason=signature_invalid`." |
| task doc :152, :160 | "ADR 0004" | "ADR 0012" |
| `docs/01-technical-specs/07-coding-standards/app.md:125-131` | "The Helper runs openconnect only from the root-owned copies … carry no extended ACL entry." | keep for dev builds, prefixed "A dev build (empty team id) runs openconnect only from …"; add: "A team-id build (task 031) copies `<app>/Contents/Helpers/openconnect/{bin/openconnect, etc/vpnc-script, etc/vpnc-wrapper, lib/<name>.dylib}` into `/Library/PrivilegedHelperTools/<bundle id>.openconnect.d/` (root, 0755, no ACL), checks each copy with `SecStaticCodeCheckValidity` (`kSecCSStrictValidate`, `kSecCSCheckNestedCode`, `kSecCSCheckAllArchitectures`) against `anchor apple generic and certificate leaf[subject.OU] = \"<team id>\" and identifier \"<its id>\"` within 5 s, then the same pin rule and `--version`, and runs that copy with `--script=` the staged wrapper; any failure is `OpenconnectUnavailable { SignatureInvalid }`, nothing spawned." |
| `app.md:108` (clippy sentence) | "`SecStaticCode::from_path` and `SecCode::path`" | "`SecStaticCode::from_path` (allowed only in `platform/codesign.rs` `check_static`, on the root-owned stage, task 031) and `SecCode::path`" |
| `app.md:151` (Packaging) | "`check-bundle.sh` checks, for `Contents/MacOS/agent`, `Contents/MacOS/helper` and every other regular file in the bundle that `lipo` reads," | "`check-bundle.sh` checks, for `Contents/MacOS/agent`, `Contents/MacOS/helper` and every other regular file in the bundle that `lipo` reads except those under `Contents/Helpers/openconnect/` (task 031: host-arch, Homebrew's minos)," + a sentence for `make bundle-openconnect`, the `sign.sh` identifier map and check-release item 15 |
| `app.md:186` (hidden flags) | "… and `helper --test-version-deadline-secs <5..=120>` …" | add "`helper --test-bundled-app <absolute app dir>` with `--test-stage-dir <absolute dir>` (task 031: the team-id verify path with the Helper's euid as owner and the identifier-only requirement)" to the debug-only list |
| `app.md:39` (layout) | "packaging/ bundle.sh, …" | add `bundle-openconnect.sh, third-party-header.md` |
| `clippy.toml:7-17` comment | "Task 030 (G3, closed list) …" | append: "Task 031: `SecStaticCode::from_path` is allowed by one `#[expect]` in `crates/helper/src/platform/codesign.rs` (`check_static`), on a root-owned staged copy." |
| `README.md:118-135` | bundle section | add `make bundle-openconnect` line and a paragraph: what is bundled, `THIRD-PARTY.md`, Known limits 1, 4 |
| `docs/01-technical-specs/05-security/threat-model.md:57` | "pinned and checked openconnect, vpnc-script and vpnc-wrapper paths" | "pinned and checked openconnect, vpnc-script and vpnc-wrapper paths (dev builds: root-owned copies; team-id builds: staged root-owned copies of the bundled files, each signature-checked against the team, task 031)" |
| `crates/core/src/openconnect/mod.rs`, `paths.rs`, `helper/src/platform/openconnect.rs`, `lib.rs` module docs | "the three pinned, root-owned files under `/Library/PrivilegedHelperTools/`" | name both sets (dev pins, release stage) |
| `docs/…/decisions/README.md` | — | row for 0012 |

Searches: `grep -rn -i "homebrew" docs/01-technical-specs README.md`; `grep -rn "PrivilegedHelperTools" docs crates packaging README.md`;
`grep -rn "ADR 0004" docs/03-backlog/tasks/p03-hardening-release/031-*`; `grep -n "from_path" clippy.toml docs`.
Spec texts (§Users and scope, NFR-PLAT-002 "Homebrew") are locked: recorded in ADR 0012 as the
spec follow-up, not edited.

## Step-by-Step Instructions

1. Core: `bundled.rs` + tests (T1–T5), `paths.rs` constants, `args.rs` `ScriptPin`/`build_for`
   (T6), `UnavailableReason::SignatureInvalid` (T7). Red first.
2. Helper: `codesign.rs` `StaticVerifier`, `SecStaticVerifier`, `check_static` (T4, T13, T14, T20).
3. Helper: `platform/bundled.rs` + `bundled_tests.rs` (T10–T12, T15, T16, T18, T19) using
   `ocui-test-support`'s fake openconnect as `bin/openconnect`.
4. Helper: `openconnect.rs` dispatch, `VerifyError`, `Verified::script` (T17); `start.rs`
   `reason_of` (T8), `start.rs`/`probe.rs` `build_for`; tunnel tests T21, T22.
5. Helper CLI D12 flags (T25), `tests/bundled_e2e.rs` (T23, T24).
6. Packaging: `lib.sh` functions, `bundle-openconnect.sh`, `third-party-header.md`, `bundle.sh`
   call, `Makefile` target, `sign.sh` map, `check-bundle.sh` exemption, `check-release.sh` item
   15; `support/packaging.rs` fake Homebrew prefix (`cc` binaries and dylibs, stub `bin/brew`
   printing per-formula JSON); `tests/bundle_openconnect.rs` T30–T37, T41, T42;
   `release_check.rs` T38, T39 (and the existing fixture gains the subtree via
   `add_release_extras`); `bundle_check.rs` T40; `app-make.test.mjs` T44.
7. ADR 0012, decisions README, docs (Doc fixes rows), T43.
8. Final writing run `make test`; claims scan; round log.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G4 each have threat line, closed allow-list, default branch and test with a test-defined construct (T11 status `-1031`, T12 socket, T33 `LC_TEST_031_UNKNOWN`); refusal = `Refused{OpenconnectUnavailable{SignatureInvalid}}` / exit 1 |
| 2 Kinds | pass | closed lists: `BundledFile` (4), `BundleReason` (11), load-command kinds (G2), load-path kinds (D8), lib name shape; unlisted → refused. §8b kinds (byte flip, Apple dylib, `/tmp` load, script edit, wrapper symlink, `DYLD_INSERT_LIBRARIES`, other team) each in T11/T13/T14/T23/T24 |
| 3 Locks | pass | one lock: the bundled-check permit (D7), held by the worker only; no other lock taken inside it; the Tunnel slot (state machine) is the outer order |
| 4 Tests | pass | every AC (1–7), §8 (rpath, upgrade, KL), §8b (7 shapes), §9b (005, 025, 017, 002), §13 (6 lines) has a row; §11 is `N/A — human QA` |
| 5 Known limits | pass | 11 entries; 4–11 go to task §8 via Doc fixes; uncovered sibling (SSO) = KL8, 029 = KL9 |
| 6 Siblings | pass | `grep -rn "cfg.verify\|PinnedLauncher\|VPNC_WRAPPER\|paths::OPENCONNECT" crates/` → start.rs, probe.rs, agent sso, core args/paths/sso; `grep -rn "walk_bundle\|identifier" packaging/` → sign.sh, check-release.sh, lib.sh; each a row |
| 7 Doc fixes | pass | searches listed under Doc fixes: `homebrew` (spec ×2 locked → ADR; README :72-73 dev rows unchanged, :118 bundle section row), `PrivilegedHelperTools` (app.md :125, threat-model :57, core/helper module docs), `ADR 0004` (task doc :47, :91, :152, :160), `from_path` (clippy.toml, app.md :108) |
| 8 Outbound order | N/A — no outbound call or job | — |
| 9 Stale text | pass | no open decision; round 1; Rust/bash idioms only |

## Notes for the orchestrator (need a ruling at plan review)

- D1 deviates from §2's wording (stage copy instead of running in place); Doc fixes rows 1, 5.
- ADR number 0004 → 0012 (0004 exists).
- §11 QA as written can't pass with an ad-hoc build (dev Helper); Doc fixes row 8.
- Known limit 4 (Homebrew `minos 26.0` vs the app's 13.0) means a release built on this host
  runs its bundled openconnect only on macOS 26+: worth a human decision before 034.
- Follow-up candidate: the Agent's SSO launcher in release installs (Known limit 8).
