# 028 — development plan

run: quick · round 1 · mode: build · plan review: yes

Tool behaviour this plan relies on was probed on this Mac (macOS 26.5, Xcode CLT) before writing it
(scratch dir in `/tmp`, nothing committed): ad-hoc `codesign --options runtime` on a shebang script
stores the signature in `com.apple.cs.*` xattrs and `codesign -d --verbose=2` prints
`flags=0x10002(adhoc,runtime)`; `codesign --force --sign -` of an app whose `Contents/MacOS/helper`
is unsigned fails `In subcomponent: …/helper`; `codesign --sign - --timestamp=none <x>.dmg` signs a
UDZO image (`Format=disk image`, `flags=0x2(adhoc)`); `ditto` keeps the script's xattrs and the
app verifies `--strict --deep` from the mounted image; `hdiutil create … -format UDZO` of a tiny app
took 7 s and `hdiutil attach -readonly -nobrowse -noautoopen -mountpoint <dir>` 4.5 s; the read-only
mount lists exactly `Applications` and `OpenConnect UI.app`; `spctl --assess --type execute` of an
ad-hoc app exits 3 (`rejected`); `xcrun stapler validate` of an unstapled app exits 65;
`notarytool submit --output-format json` prints "a single update … at the end" (its `--help`);
`plutil -extract status raw -o - -` reads a JSON object from stdin and exits 1 on a missing key or
non-JSON input.

## Decisions for the plan reviewer

| #   | Decision | Why | Alternative rejected |
| --- | --- | --- | --- |
| D1 | The chain is `packaging/release.sh <release\|adhoc> <app>`; the Makefile runs the credentials check (release only), then `make bundle`, then `release.sh` on `target/release/bundle/OpenConnect UI.app`. | The post-bundle chain is testable on a fixture app in seconds; `make bundle` is a two-target cargo release build (minutes) that tests must not run. | `release.sh` calling `make bundle` itself with a test-only `--app` knob (a test flag in a release script). |
| D2 | Credentials are checked twice, by construction first: the first recipe line of `make release` is `bash packaging/release.sh check-credentials`, and `release.sh release` calls the same function before its first step. `SIGN_IDENTITY` passes when non-empty and not `-`; `NOTARY_PROFILE` when non-empty. | AC3: exit before any `codesign`/`xcrun` (and before `cargo`). `-` is the ad-hoc identity: a release with it would upload an ad-hoc app to Apple. | Checking only in `sign.sh`/`notarize.sh` (bundle would already have run). |
| D3 | `make release` without credentials: `release.sh` exits 1; make prints `make: *** [release] Error 1` and itself exits 2 (make's rule, as `make perf` in 017 D2). Tests assert make's exit 2 + `[release] Error 1` + the named variables, and `release.sh check-credentials`'s own exit 1. | AC3 says "exits 1": that is the script's code; make never exits 1 for a failed recipe. | — (task doc wording: Doc fixes DF1). |
| D4 | Ad-hoc chain: the same `sign.sh` walk with `--adhoc`: `--sign - --timestamp=none --options runtime`; no notarization, no staple, no `spctl`. | Ad-hoc signatures can't carry a secure timestamp; keeping the hardened runtime makes `check-release.sh adhoc` check the runtime flag on the same files a release has. | Ad-hoc without runtime (then the runtime check would differ between modes). |
| D5 | `sign.sh` classifies the whole tree first (closed kind list, G1), refuses on any unknown kind before signing anything, then signs each nested code file alone, verifies each (`codesign --verify --strict <file>`, refuses naming it), then signs the app and runs `codesign --verify --strict --deep`. Nested bundles (dotted directory names other than `*.lproj`) are refused, not signed. | AC2 + inside-out: with nested bundles refused, all nested code is single files, so "inside-out" is "every nested file, then the app". 031 puts its files in `Contents/Helpers/openconnect/{bin,lib,etc}` (plain directories), so it needs no nested bundle. | Sorting by depth and signing nested bundles (no task needs one; unknown bundle kinds would sign in an unchecked way). |
| D6 | The DMG's `-adhoc` label comes from the app's signature (`flags` bit `0x2` read from `codesign -d`), not from a flag: ad-hoc → `OpenConnect-UI-<v>-adhoc.dmg`, another signature → `OpenConnect-UI-<v>.dmg`, unsigned or unreadable → refused. `check-release.sh` checks the name matches its mode. | A DMG can't be labelled wrongly by a caller; `make dmg` of a plain `make bundle` output (ad-hoc) is labelled too. | A `--adhoc` flag on `dmg.sh`. |
| D7 | `check-release.sh` checks the app **inside the mounted DMG** (what ships), mounting it read-only at a `mktemp -d` mount point and detaching on exit (trap). | The DMG is the release artifact; the app in `target/` may differ from what got packed. | Checking `target/release/bundle/OpenConnect UI.app`. |
| D8 | Notarization result: `xcrun notarytool submit <file> --keychain-profile <p> --wait --output-format json`, the `status` and `id` keys read with `plutil -extract … raw` from its stdout; passes only when the submit exits 0 **and** `status` is exactly `Accepted`. | §8: a rejection stops the chain and prints `xcrun notarytool log <id> --keychain-profile <p>`; `--wait` alone does not prove acceptance. | Parsing the normal (text) output. |
| D9 | `packaging/app-meta.sh` prints `<bundle id> <version>` from `cargo metadata` (the reading `bundle.sh` does inline today, moved, not changed); `bundle.sh` and `release.sh` use it; the expected build is `BUILD_NUMBER` (default 1, as `bundle.sh`). | One source for the values `check-release.sh` compares the shipped Info.plist with. | Passing id/version from the Makefile. |
| D10 | Release-mode tests use stub `codesign` / `xcrun` / `spctl` written in the test: the stub `codesign` turns a non-`-` identity into an ad-hoc signature, and rewrites `codesign -d` output (`Signature=adhoc` → `Authority=Developer ID Application: Test (TESTTEAM01)` + `Timestamp=…`, `flags=0x10002(adhoc,runtime)` → `flags=0x10000(runtime)`); everything else runs the real `/usr/bin/codesign`. Ad-hoc tests use the real tools only. | Known limit 1: no Developer ID on this Mac; the release branch of every check still gets a red and a green test. | Leaving release mode untested until QA. |

## Architecture & Design

### Files and items

| File | Change | Contents |
| --- | --- | --- |
| `packaging/lib.sh` | new (sourced, not run) | `code_kind <file>` → `macho` / `script` / `data` / `unknown` (G1); `cd_flags <file>` → the CodeDirectory `flags` hex of `codesign -d --verbose=2` (exit 1 when there is no `CodeDirectory … flags=0x<hex>` line); `walk_bundle <app>` → fills `CODE_FILES` (NUL-safe array of relative paths, kinds `macho`/`script`) and `REFUSED` (messages) by `find "$app" -mindepth 1 -print0`, classifying each entry (G1). |
| `packaging/app-meta.sh` | new | `cargo metadata --format-version 1 --no-deps --locked` → node → `<bundle id> <version>` (the code `bundle.sh` has now). Exit 1 when either is missing. |
| `packaging/bundle.sh` | edit | reads `BUNDLE_ID VERSION` from `app-meta.sh`; nothing else changes. |
| `packaging/sign.sh` | rewrite (same name, same default) | `usage: bash packaging/sign.sh [--adhoc] [<app>]`; default app `target/release/bundle/OpenConnect UI.app`. Release mode: G2b identity check (exit 1, names `SIGN_IDENTITY`; `-` refused naming `make release-adhoc`) before any tool. Then: app missing → exit 1; `CFBundleExecutable` read with plutil (missing → exit 1); `rm -rf Contents/_CodeSignature`; `walk_bundle`; any `REFUSED` → print each, exit 1, nothing signed; sign each code file except the main executable (`Contents/MacOS/helper` with `packaging/helper.entitlements`, every other file without entitlements) with `--force --options runtime` + identity args; `codesign --verify --strict` each → failure prints `sign: <rel> is not signed (left unsigned)` and exits 1 before the app is signed; sign the app with `packaging/agent.entitlements`; `codesign --verify --strict --deep --verbose=2 <app>` (failure → exit 1). Identity args: release `--sign "$SIGN_IDENTITY" --timestamp`; `--adhoc` `--sign - --timestamp=none`. Unknown option or more than one path → exit 2. |
| `packaging/notarize.sh` | edit | `usage: bash packaging/notarize.sh [<path>]`; default the app. G2c `NOTARY_PROFILE` check first (unchanged message). Path kinds (G4): a directory named `*.app` → `ditto -c -k --keepParent` to `<dir>/<name>.zip`, submit the zip; a regular file named `*.dmg` → submit it; else exit 1 `notarize: <path> is not an .app directory or a .dmg file`. Submit (D8, G3); accepted → `xcrun stapler staple <path>` (failure → exit 1 `notarize: stapling <name> failed`); rejected → exit 1 with the `notarytool log` command (UUID id) or `xcrun notarytool history --keychain-profile <p>` (no/odd id). |
| `packaging/dmg.sh` | new | `usage: bash packaging/dmg.sh <app>`; version = `CFBundleShortVersionString` of the app (plutil), G5 charset check; label from the app's signature (D6, G6); out = `<dir of app>/OpenConnect-UI-<v>[-adhoc].dmg`; staging `<dir of app>/dmg-staging` (removed first and on exit): `ditto <app> "<staging>/OpenConnect UI.app"`, `ln -s /Applications <staging>/Applications`; `rm -f <out>`; `hdiutil create -volname "OpenConnect UI" -srcfolder <staging> -format UDZO -ov -o <out>`; prints `dmg: <out>`. Exit 1 on any failure, 2 usage. |
| `packaging/check-release.sh` | new | `usage: bash packaging/check-release.sh <adhoc\|release> <dmg> <bundle id> <version> <build>`; the closed check list in _check-release items_ below; every failure printed `check-release: <item>` (stderr); exit 0 all pass (`check-release: ok` on stdout), 1 any fails, 2 usage. |
| `packaging/release.sh` | new | `usage: bash packaging/release.sh check-credentials \| release <app> \| adhoc <app>`. Steps (each `step <name> <cmd…>`: on non-zero prints `release: step <name> failed` and exits 1). `release`: credentials (D2) → `sign` (`sign.sh <app>`) → `notarize-app` (`notarize.sh <app>`, staples the app) → `dmg` (`dmg.sh <app>`) → `sign-dmg` (`codesign --force --sign "$SIGN_IDENTITY" --timestamp <dmg>` then `codesign --verify --strict <dmg>`) → `notarize-dmg` (`notarize.sh <dmg>`, staples it) → `verify` (`check-release.sh release <dmg> <id> <version> <build>`). `adhoc`: `sign` (`sign.sh --adhoc <app>`) → `dmg` → `sign-dmg` (`--sign - --timestamp=none`) → `verify` (`check-release.sh adhoc …`). id/version from `app-meta.sh` (step `meta`, before `sign`), build = `${BUILD_NUMBER:-1}`. Prints `release: <dmg>` at the end. |
| `Makefile` | edit | targets `dmg`, `release`, `release-adhoc` (+ `.PHONY`); help text of `sign` / `notarize` updated. `release`: line 1 `@bash packaging/release.sh check-credentials`, line 2 `@$(MAKE) -s bundle \|\| { echo "release: step bundle failed" >&2; exit 1; }`, line 3 `@bash packaging/release.sh release "target/release/bundle/OpenConnect UI.app"`. `release-adhoc`: lines 2–3 with `adhoc`. `dmg`: `@bash packaging/dmg.sh "target/release/bundle/OpenConnect UI.app"`. None is in `check`. |
| `crates/agent/tests/support/packaging.rs` | new | the fixture code moved out of `bundle_check.rs` (`compile`, `Macho`, `lipo`, `put`, `bundle`, `sh`, `repo`), plus `stub_dir()` writers (recording stubs, the D10 codesign stub), `mount(dmg) -> Mounted` (detach on drop) and `parallel(cases, f)` (scoped threads). |
| `crates/agent/tests/bundle_check.rs` | edit | `#[path = "support/packaging.rs"] mod packaging;` — test bodies unchanged. |
| `crates/agent/tests/release_check.rs` | new | the Test table's `RC-*` tests. |
| `README.md`, `app.md` | edit | Doc fixes. |

### G1 — kinds of an entry under the app (closed list, first match wins)

| Entry | Kind | `sign.sh` | `check-release.sh` |
| --- | --- | --- | --- |
| directory `Contents` or any directory below it whose name has no `.`, or ends in `.lproj` | plain directory | walked | walked |
| any other directory (`X.framework`, `X.app`, `X.bundle`, `Plug.weird`, …) | nested bundle / unknown | refused: `sign: <rel>: nested bundle or unknown directory kind (not signed by this script)` | fail, same text |
| any entry in the app root other than `Contents` | outside `Contents` | refused: `sign: <rel>: outside Contents` | fail |
| symlink | link | not followed, left to the app's seal (`codesign --verify --strict` checks its target) | not followed |
| regular file that `lipo -archs` reads | `macho` | signed | verified + runtime (+ release signer) |
| regular file whose first two bytes are `#!` | `script` | signed | same |
| regular file with no execute bit (u/g/o) | `data` | sealed by the app's signature only | not checked alone |
| regular file with an execute bit, neither of the above | `unknown` | refused: `sign: <rel>: executable of unknown kind (not a Mach-O or a #! script)` | fail, same text |
| anything else (fifo, socket, device) | `unknown` | refused: `sign: <rel>: not a regular file, directory or symlink` | fail |

Mach-O is decided by `lipo -archs` succeeding (the rule `check-bundle.sh` uses), before the execute
bit: a `0644` dylib is still `macho`; a `0644` `#!` file is still `script`.

### check-release items (closed list; all run, each failure named)

| # | Item | Mode |
| --- | --- | --- |
| 1 | usage: mode in {`adhoc`, `release`}, 5 args, non-empty id/version/build → else exit 2 | both |
| 2 | DMG basename is `OpenConnect-UI-<version>-adhoc.dmg` (adhoc) / `OpenConnect-UI-<version>.dmg` (release) | both |
| 3 | `codesign --verify --strict <dmg>` passes; release: its `cd_flags` has no `0x2` bit and `codesign -d` shows `Authority=Developer ID Application: ` | both / release |
| 4 | `hdiutil attach -readonly -nobrowse -noautoopen -mountpoint <tmp> <dmg>` succeeds (else `DMG does not mount`, items 5–10 skipped) | both |
| 5 | the volume's top-level entries are exactly `OpenConnect UI.app` (a directory) and `Applications` (a symlink whose `readlink` is `/Applications`); each missing or extra entry named | both |
| 6 | `bash packaging/check-bundle.sh <mounted app> <id> <version>` exits 0 (017: plist, archs, `minos`, `codesign --verify`) | both |
| 7 | `CFBundleVersion` (plutil) is exactly `<build>` | both |
| 8 | `codesign --verify --strict --deep <mounted app>` passes | both |
| 9 | `walk_bundle` refuses nothing (G1), and each `macho`/`script` file: `codesign --verify --strict` passes (else `<rel>: not signed or not valid`); `cd_flags` has bit `0x10000` (else `<rel>: no hardened runtime flag`); release: no `0x2` bit (else `<rel>: ad-hoc signature in a release`), `codesign -d` shows `Authority=Developer ID Application: ` and a `Timestamp=` line (else `<rel>: not signed with a Developer ID and a timestamp`) | both / release |
| 10 | release: `spctl --assess --type execute <mounted app>` exits 0 | release |
| 11 | release: `spctl --assess --type open --context context:primary-signature <dmg>` exits 0 | release |
| 12 | release: `xcrun stapler validate <mounted app>` and `xcrun stapler validate <dmg>` exit 0 (else `app: no stapled ticket` / `DMG: no stapled ticket`) | release |

### Core vs platform, threads, IPC

- Core: no change; no Rust product code changes (task §4c: scripts only).
- Threads: N/A. IPC: N/A. Stored data: none; the scripts read only the identity *name* and the
  keychain profile *name* from the environment and pass each as one argv element (no shell `eval`).

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list (passes) | Default branch (refuses) + its test |
| --- | --- | --- | --- | --- | --- |
| G1 code-kind walk (`lib.sh walk_bundle`, used by `sign.sh` and `check-release.sh`) | tool output (`lipo -archs` exit), file header bytes (`head -c 2`), `find -type` / `stat` mode bits; never a source regex | every Mach-O and `#!` script in the bundle is signed alone before the app, with the hardened runtime | protects against shipping nested code that `codesign --deep` does not treat as code (a Mach-O in `Contents/Resources` is sealed as a resource) or that an unsigned leftover breaks Gatekeeper; does not protect against code in a format that is neither (e.g. a `0644` Python file without `#!`: data, sealed only — Known limit 3) | the G1 table rows `plain directory`, `link`, `macho`, `script`, `data` | the last `case` arm in `walk_bundle` (`*) REFUSED+=…`) → RC-S3 rows: an executable file of bytes written in the test (`\x00OCUI-TEST-KIND\n`), a dir `Plug.weird`, a fifo, an entry outside `Contents` |
| G2a release credentials (`release.sh check_credentials`) | first command of the `release` recipe and of `release.sh release` (by construction: it precedes every tool call in both) | `make release` calls no `codesign`, `xcrun`, `hdiutil`, `ditto`, `spctl` or `cargo` without both credentials | protects against a half release (bundle built, signing fails) and an ad-hoc upload; does not check that the identity exists in the keychain (codesign does, in step `sign`) | `SIGN_IDENTITY` non-empty and ≠ `-`; `NOTARY_PROFILE` non-empty | else exit 1 naming each failing variable → RC-M1 table (5 rows) |
| G2b `sign.sh` identity (release mode) | same check, first statement | `make sign` never signs ad-hoc by accident | — | non-empty, ≠ `-` | exit 1 → existing `sign_and_notarize_name_what_they_need` + RC-S5 (`-`) |
| G2c `notarize.sh` profile | unchanged | — | — | non-empty | existing test |
| G3 notarization result | `plutil -extract status raw` of the JSON on stdout (parsed) + the submit exit code | only an accepted submission is stapled and continues the chain | protects against stapling/continuing after a rejection, a timeout or an unreadable answer | exit 0 **and** `status` = `Accepted` | anything else → exit 1, no staple → RC-N2 rows incl. status `OCUI-Test-Unknown` and non-JSON output |
| G3b submission id echo | bash pattern on the parsed `id`: 36 chars of `[0-9A-Fa-f-]` | the printed command is safe to paste | protects the human from pasting a crafted id | a UUID-shaped id → `xcrun notarytool log <id> --keychain-profile <p>` | else the `history` command, the id not printed → RC-N2 row `id "x; rm -rf ~"` |
| G4 notarize path kind | `[ -d ]` + name suffix / `[ -f ]` + suffix | only an app or a DMG is submitted | — | dir `*.app`, regular file `*.dmg` | else exit 1 → RC-N3 (`notes.txt`, a dir `x.dmg`, missing path) |
| G5 version in the DMG name (`dmg.sh`) | bash `case` on the plist value | the DMG path stays in the app's directory | protects against `/` or `..` in a version making `hdiutil` write elsewhere | non-empty, only `[0-9A-Za-z.-]`, not starting with `.` | else exit 1 `dmg: version '<v>' is not a plain version` → RC-D3 (`1.0/../x`, `.hidden`, empty) |
| G6 DMG label (`dmg.sh`) | `cd_flags` (parsed `codesign -d` field) | an ad-hoc app is always in a `-adhoc` DMG | protects against an ad-hoc build shipped under a release name | signed with bit `0x2` → `-adhoc`; signed without it → plain | unsigned / no `flags=` → exit 1 `dmg: <app> is not signed` → RC-D2 |
| G7 DMG top level (`check-release` item 5) | `find <mnt> -mindepth 1 -maxdepth 1` + `-d` / `readlink` | the DMG holds the app and the Applications link only | protects against extra or wrong content shipped | exactly the two entries | any other entry (hidden ones too) named → RC-C1 rows |

## Test Table

All tests are in `crates/agent/tests/release_check.rs` unless noted; "stubs" are shell scripts the
test writes into a temp dir put first on `PATH`; recording stubs append `<tool> <args>` to a
`calls` file. Fixture dirs contain a space (`dir with space/`) so every path is quoted.

| source | test | red → green assertions | status |
| --- | --- | --- | --- |
| AC1, §13.1 | RC-R1 `release_adhoc_makes_a_labelled_dmg_with_the_app_and_applications_link` — fixture app (universal-13 `agent`, `helper`; unsigned (`codesign --remove-signature`) Mach-O `Contents/Helpers/tool`, `0644` Mach-O `Contents/Helpers/lib/libx.dylib`; `#!` script `Contents/Helpers/wrap.sh` (unsigned); `0644` `#!` file `Contents/Helpers/etc/script`; data `Contents/Resources/notes.txt`) → `release.sh adhoc <app>` | red: script missing (exit 127). green: exit 0; `<dir>/OpenConnect-UI-<CARGO_PKG_VERSION>-adhoc.dmg` exists; the test mounts it itself: entries exactly `{"Applications", "OpenConnect UI.app"}`, `read_link(Applications) == "/Applications"`; `codesign --verify --strict --deep` of the mounted app exit 0; for each of the 6 code files `codesign --verify --strict` exit 0 and `codesign -d` stderr contains `Signature=adhoc` and `(adhoc,runtime)`; `notes.txt` `codesign -d` exit 1 (sealed only); DMG `codesign --verify --strict` exit 0; stdout ends with `release: <dmg>` | planned |
| AC1, §13.1 (real build) | probe P-R: `make release-adhoc` on the real workspace | exit 0, last line `release: …/OpenConnect-UI-0.1.0-adhoc.dmg`, `check-release: ok` | planned (Commands run row) |
| AC2, §13.2 | RC-S1 `sign_refuses_a_left_unsigned_file_naming_it` — table: Mach-O `Contents/Helpers/tool`, script `Contents/Helpers/wrap.sh`, Mach-O `Contents/MacOS/helper`, Mach-O `Contents/Helpers/my tool` (space); stub `codesign` that exits 0 without signing when `--sign` targets `$OCUI_SKIP`, else runs `/usr/bin/codesign` | red (planted, `OCUI_SKIP` set): exit 1; stderr contains `sign: <rel> is not signed (left unsigned)`; the `calls` file has no `--sign` call on the app path. green (same fixture, `OCUI_SKIP` unset): exit 0 | planned |
| AC2 (positive walk) | RC-S2 `sign_signs_every_nested_code_file_with_the_runtime` — the RC-R1 fixture, `sign.sh --adhoc <app>` | each of the 6 code files: `codesign -d` shows `runtime`; `notes.txt` not signed alone; `Contents/MacOS/helper` signed before the app (calls order); exit 0 | planned |
| G1 default branch | RC-S3 `sign_refuses_unknown_kinds_before_signing_anything` — table: exec file with test bytes `\x00OCUI-TEST-KIND\n`; dir `Contents/Resources/Plug.weird`; dir `Contents/PlugIns/X.framework`; fifo `Contents/Resources/pipe`; file `<app>/stray` | each: exit 1, stderr names `<rel>` with its G1 message; `calls` has no `--sign`; a dir `Contents/Resources/en.lproj` and a `0644` text file pass (green row: exit 0) | planned |
| G1 link | RC-S4 `sign_leaves_symlinks_to_the_seal` — `Contents/Resources/link → notes.txt` passes (exit 0); `Contents/Resources/out → /etc/hosts` → exit 1 (final `--strict --deep` verify) | planned (P2 probe confirms codesign refuses the outside link; if it does not, the row becomes a G1 refusal of links leaving the app and the plan's Known limits change) |
| G2b, §9b | existing `bundle_check::sign_and_notarize_name_what_they_need` + RC-S5 `sign_refuses_the_adhoc_identity_in_release_mode` (`SIGN_IDENTITY=-`, no `--adhoc`) and unknown option `--bogus` | existing: unchanged asserts. RC-S5: exit 1, stderr contains `make release-adhoc`, no stub call; `--bogus` exit 2 | planned |
| AC3, §13.3 | RC-M1 `make_release_without_credentials_calls_no_tool` — table: neither set; only `SIGN_IDENTITY=Developer ID Application: T (X)`; only `NOTARY_PROFILE=p`; both empty strings; `SIGN_IDENTITY=-` + `NOTARY_PROFILE=p`. `make -s release`, `HOME` a temp dir, `PATH` = recording stubs (`codesign`, `xcrun`, `hdiutil`, `ditto`, `spctl`, `cargo`, `lipo`, `node`) `:/usr/bin:/bin`, make vars removed | each: make exit 2; stderr contains `[release] Error 1` and exactly the failing names (`SIGN_IDENTITY` / `NOTARY_PROFILE` / `make release-adhoc` for `-`) and not the passing one; `calls` file absent | planned |
| AC3 (script layer) | RC-M2 `release_script_checks_credentials_first` — `release.sh release <app>` with neither set, same stubs | exit 1, names both, `calls` absent | planned |
| AC4, §13.4 | RC-C0 `check_release_accepts_a_good_adhoc_release` — RC-R1 output | exit 0, stdout `check-release: ok\n` | planned |
| AC4, §13.4 | RC-C1 `check_release_fails_on_each_planted_adhoc_defect` — table (parallel), each a fixture signed by `sign.sh --adhoc` then changed, packed by `dmg.sh`, DMG signed ad-hoc: unsigned Mach-O `Contents/Resources/extra` (copied in **before** the app signature, so `--deep` passes) → `Contents/Resources/extra: not signed`; Mach-O added after signing `Contents/MacOS/late` → item 8 fails and `Contents/MacOS/late: not signed`; helper re-signed without runtime (then app re-signed) → `Contents/MacOS/helper: no hardened runtime flag`; app signed without runtime → `Contents/MacOS/agent: no hardened runtime flag`; agent `Universal14` → `Contents/MacOS/agent (x86_64): minos is '14.0', not 13.0`; `CFBundleVersion` `2` → `CFBundleVersion is '2', not 1`; short version `9.9.9` → `CFBundleShortVersionString is not`; exec file of test bytes → `executable of unknown kind`; DMG: extra `README.txt` → `DMG holds an extra entry: README.txt`; `Applications → /tmp` → `Applications is not a link to /Applications`; no `Applications` → `Applications is missing`; DMG unsigned → `DMG: codesign --verify failed`; DMG renamed without `-adhoc` → `DMG name is not OpenConnect-UI-<v>-adhoc.dmg`; a text file named `.dmg` → `DMG does not mount` | each: exit 1 and stderr contains its message; the good RC-C0 run is the green side | planned |
| AC4 (release mode), §13.4 | RC-C2 `check_release_release_mode` — D10 stubs (`codesign` rewrite, `spctl`, `xcrun stapler validate` recording; failures chosen by env `OCUI_FAIL=<item>`), fixture signed by `sign.sh` with `SIGN_IDENTITY=Test` through the stub, DMG named without `-adhoc` | green: exit 0, `calls` contains `spctl --assess --type execute <app>`, `spctl --assess --type open --context context:primary-signature <dmg>`, `xcrun stapler validate <app>`, `xcrun stapler validate <dmg>`. red rows: app not stapled → `app: no stapled ticket`; DMG not stapled → `DMG: no stapled ticket`; spctl rejects app / DMG → `spctl rejected the app` / `spctl rejected the DMG`; stub leaves `Contents/MacOS/helper` ad-hoc in `-d` output → `Contents/MacOS/helper: ad-hoc signature in a release`; no `Timestamp=` line → `not signed with a Developer ID and a timestamp`; DMG named `-adhoc` → `DMG name is not OpenConnect-UI-<v>.dmg` | planned |
| check-release usage | RC-C3 `check_release_usage` — 4 args; mode `beta`; empty build | exit 2, `usage:` | planned |
| §8 same name | RC-D1 `dmg_replaces_a_previous_image` — junk bytes at the DMG path, then `dmg.sh <app>` | exit 0; `hdiutil imageinfo <dmg>` exit 0; no `dmg-staging` left | planned |
| G6 | RC-D2 `dmg_label_follows_the_signature` — ad-hoc app → `-adhoc.dmg`; app via D10 stub → plain name; unsigned app → exit 1 `is not signed`, no DMG | planned |
| G5 | RC-D3 `dmg_refuses_a_version_that_is_not_plain` — `1.0/../x`, `.hidden`, empty → exit 1, no file outside `<dir>`; `1.2.3-rc.1` passes | planned |
| §8 rejected, G3 | RC-N2 `notarize_stops_unless_accepted` — stub `xcrun` (`notarytool submit` prints `$OCUI_NOTARY_JSON`, exits `$OCUI_NOTARY_EXIT`; `stapler staple` records): `Accepted`/0 → exit 0, staple called with the path; `Invalid` + UUID id → exit 1, stderr contains `xcrun notarytool log <uuid> --keychain-profile ocui-test`; `Rejected`; `OCUI-Test-Unknown`; `In Progress`; `Accepted` but exit 1; `not json`; empty output + exit 1 → each exit 1, `stapler` absent from `calls`; id `x; rm -rf ~` → stderr has `notarytool history` and not the id; staple stub exits 1 → exit 1 `stapling … failed` | planned |
| G4 | RC-N3 `notarize_takes_an_app_or_a_dmg` — `.app` dir → `ditto` + submit `<name>.zip`; `.dmg` file → submit it, no `ditto`; `notes.txt`, a dir named `x.dmg`, a missing path → exit 1, no `xcrun` call | planned |
| §8 rejected (chain), §9b | RC-M3 `release_chain_order_and_stops` — `release.sh release <fixture>` with D10 stubs + recording `xcrun`: all accepted → exit 0, `calls` order: `codesign` sign nested files → sign app → `notarytool submit …zip` → `stapler staple <app>` → `codesign` sign DMG → `notarytool submit <dmg>` → `stapler staple <dmg>` → validate ×2 / spctl ×2; app rejected → exit 1, stderr `release: step notarize-app failed` + the log command, no DMG file, no later call; DMG rejected → `release: step notarize-dmg failed`, no `stapler staple <dmg>`; stub `codesign` fails the app sign → `release: step sign failed`, no `xcrun` call | planned |
| D9, §9b `bundle.sh` | RC-A1 `app_meta_prints_the_bundle_id_and_version` | stdout == `"{BUNDLE_ID} {CARGO_PKG_VERSION}\n"`; `make bundle` reuse proven by P-R | planned |
| Make targets | RC-M4 `make_help_lists_the_release_targets_and_check_runs_none` | `make help` names `dmg`, `release`, `release-adhoc`; `make -n check` line unchanged (no new target) | planned |
| §9b check-bundle | existing `bundle_check` tests on the moved fixture code | unchanged asserts, all pass | planned |
| §13.5 QA | real Developer ID signing, notarization, `spctl`, stapling | — | N/A — Known limit 1: no Developer ID certificate on this Mac; QA step (task §11) |
| §8b | — | — | N/A — task not security_sensitive or data_loss |
| Checklist: roles, state transitions, concurrency, UI states, UI thread, OS events, IPC, Keychain | — | — | N/A — scripts only: no role, state machine, UI, thread, IPC message or OS event in the change; two `make release` runs at once share `target/` paths (Known limit 5) |
| Checklist: external failure | RC-N2, RC-M3 (notary rejection, submit failure, staple failure, sign failure) | as above | planned |
| Checklist: boundaries | RC-D3 (version charset), RC-M1 (empty string vs unset), RC-C1 (`CFBundleVersion` 1 vs 2) | as above | planned |
| Checklist: secrets | RC-M1/RC-M3: stubs record argv; assert the argv holds only the identity name and profile name passed, no other env value | `calls` lines contain `--keychain-profile <p>` and nothing from a planted `OCUI_SECRET_PROBE` env var | planned |
| Claims | `node scripts/claims-scan.mjs` rows in the round log | — | planned |

## Threat & Probe Matrix

| Probe | Expected |
| --- | --- |
| P1 Mach-O copied into `Contents/Resources` before the app signature, left unsigned | `codesign --verify --strict --deep` of the app passes (treated as a resource); `check-release` item 9 fails it; `sign.sh` signs it (RC-S2 / RC-C1) |
| P2 symlink in `Contents/Resources` to `/etc/hosts` | `codesign --verify --strict` fails (`invalid destination for symbolic link`); if not, G1 adds a refusal (RC-S4 note) |
| P3 file names with spaces / a newline in the bundle | NUL-separated walk; names printed as found; RC-S1 row `my tool` |
| P4 `make release SIGN_IDENTITY=- NOTARY_PROFILE=p` | refused at line 1 (RC-M1) |
| P5 notarytool exits non-zero while printing `Accepted` | refused (RC-N2) |
| P6 repo or output path with spaces | every path quoted; fixtures live in `dir with space/` |
| P7 Ctrl-C / failure while the DMG is mounted in `check-release` | `trap … EXIT INT TERM` detaches (`hdiutil detach`, then `-force`) and removes the mount dir; SIGKILL leaves the mount (Known limit 6) |
| P8 version `1.0/../x` in the plist | refused before `hdiutil` (RC-D3) |
| P9 id with shell characters from notarytool | not echoed (RC-N2) |
| P10 `0644` dylib, `0644` `#!` file | classified by content: signed (RC-R1) |
| P11 hidden `.DS_Store` on the DMG's top level | item 5 fails it (closed two-entry list) |
| P12 hdiutil concurrency: RC-C1 rows build and mount images in parallel threads | each uses its own temp dir and mount point; run the test twice in a row during the build |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `packaging/bundle.sh` ad-hoc signing (helper, then app; no runtime) | signs the bundle | unchanged; `sign.sh` re-signs over it (`--force`, `_CodeSignature` removed first) | RC-R1, P-R |
| `make sign` / `make notarize` (human targets) | sign / notarize the app | now run the walk / the JSON check; same defaults and credential messages | existing test, RC-S*, RC-N* |
| `packaging/check-bundle.sh` (017) | Mach-O rule (`lipo -archs`), codesign verify | reused unchanged by item 6; `lib.sh` uses the same Mach-O rule | existing tests |
| `packaging/bundle-id.sh` (helper-install) | reads the bundle id from cargo metadata | unchanged (separate copy kept; it runs before `sudo`) | Known limit 7 |
| 025 `vpnc-wrapper.sh`, 029 LaunchDaemon plist, 031 `Contents/Helpers/openconnect/{bin,lib,etc}` (later tasks) | add code to the bundle | the walk signs `#!` scripts, Mach-O binaries and dylibs in plain directories; a plist is data | §9b; 031's single-arch dylibs would fail `check-bundle`'s universal rule (Known limit 8) |
| 034 release CI (per-architecture DMGs) | runs `make release` / `check-release.sh` | not built yet | Known limit 8 |

## Outbound order

- The external writes are `notarytool submit` (upload to Apple) ×2 and `stapler staple` (fetches a
  ticket, writes the file). Before the first: credentials (G2a), `app-meta.sh`, the whole G1
  classification and every signature verified (`sign` step) — a refusal there means zero
  submissions (RC-M3 row "sign failed → no `xcrun` call").
- Provider outcomes: `Accepted` → staple; `Invalid` / `Rejected` / any other status / non-JSON /
  non-zero exit → stop, print the `log` (or `history`) command (RC-N2); staple failure → stop
  (RC-N2). The DMG is submitted only after the app is accepted and stapled (RC-M3).
- No job, no requeue, no deadline of ours: `--wait` blocks until Apple answers (Known limit 2).

## Known limits

1. No Developer ID certificate on this Mac (task §8 KL1): real `codesign --timestamp` with an identity, `notarytool`, `stapler` and `spctl` run only at QA; tests exercise the release branches through stubs (D10).
2. The `notarytool submit --output-format json` shape (`id`, `status`, value `Accepted`) and its exit codes are from Apple's help text, unverified until the first real submission; any other shape stops the chain (G3). There is no `--timeout`: a hung Apple service is stopped with Ctrl-C.
3. Code that is neither a Mach-O (`lipo -archs` reads it) nor a `#!` script and has no execute bit (e.g. a `0644` `.py` module, a static archive) is data: sealed by the app's signature, not signed alone.
4. Nested bundles (any directory with a `.` in its name other than `*.lproj`) are refused, not signed; a task that needs one extends G1.
5. Two `make release` / `release-adhoc` runs at once in one checkout share `target/release/bundle/` and `dmg-staging`: not supported.
6. A `check-release.sh` killed with SIGKILL leaves its read-only mount (`hdiutil detach <mnt>` by hand).
7. `bundle-id.sh` keeps its own cargo-metadata read (it runs before `sudo` for `helper-install`); `app-meta.sh` is the copy `bundle.sh` and `release.sh` use.
8. `check-release.sh` reuses `check-bundle.sh`'s universal rule (`x86_64 arm64`, `minos 13.0` for every Mach-O): single-arch files (031's dylibs, 034's per-architecture DMGs) fail it until those tasks change the rule.
9. The ad-hoc DMG's app opens with a Gatekeeper prompt (right-click → Open); launching it is the QA step (task §11).

Limits 2–9 are new: task doc §8 rows for the orchestrator (DF2).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| DF1 task doc `028-…md:76-77` (AC3) | "`make release` without `SIGN_IDENTITY` or `NOTARY_PROFILE` exits 1 before any `codesign` or `xcrun` call, naming what's missing" | "`make release` without `SIGN_IDENTITY` or `NOTARY_PROFILE` (or with `SIGN_IDENTITY=-`) stops with `Error 1` (`release.sh` exits 1; make itself exits 2) before any `codesign`, `xcrun` or `cargo` call, naming what's missing" — orchestrator |
| DF2 task doc `028-…md` §8 Known limits | 1 item | add Known limits 2–9 of this plan — orchestrator |
| DF3 `docs/01-technical-specs/07-coding-standards/app.md:36` | "`packaging/                 bundle.sh, check-bundle.sh, sign.sh, notarize.sh, entitlements, icon-1024.png`" | "`packaging/                 bundle.sh, check-bundle.sh, sign.sh, notarize.sh, dmg.sh, release.sh, check-release.sh, lib.sh, app-meta.sh, bundle-id.sh, entitlements, icon-1024.png, …`" (the existing `helper-install.sh`, `vpnc-wrapper.sh` named too) |
| DF4 `app.md:143-149` _Packaging and release_ | "`make sign` signs it inside-out with the Developer ID certificate, `--options runtime` and the entitlements in `packaging/`; `make notarize` submits it with `xcrun notarytool submit --wait` and staples the ticket." | "`make sign` (`packaging/sign.sh`) classifies every entry under the app (closed list: plain directories, symlinks, Mach-O files, `#!` scripts, data files without an execute bit; any other entry, a nested bundle or an executable of unknown kind is refused before anything is signed), signs each Mach-O and script alone with `--options runtime` (the Helper with `helper.entitlements`), refuses one left unsigned, then signs the app with `agent.entitlements`; `make notarize` submits the app or a DMG with `xcrun notarytool submit --wait --output-format json`, continues only on status `Accepted` and staples the ticket. `make dmg` packs the app and an `Applications` link into `OpenConnect-UI-<version>.dmg` (`-adhoc` when the app's signature is ad-hoc); `make release` (human: `SIGN_IDENTITY` and `NOTARY_PROFILE`, checked before anything runs) is bundle → sign → notarize the app → dmg → sign the DMG → notarize the DMG → `packaging/check-release.sh`; `make release-adhoc` is the same chain with ad-hoc signatures and no notarization." + `make dmg`/`release-adhoc` added to "none of them is part of `check`" |
| DF5 `README.md:118-129` _Bundle, sign, notarize_ | the 4-command block and two sentences | heading "Bundle, sign, notarize, release"; add `make dmg`, `make release-adhoc`, `make release SIGN_IDENTITY=… NOTARY_PROFILE=…`; the step list; what each credential is (identity name in the login keychain; notarytool keychain profile from `xcrun notarytool store-credentials`); a rejected notarization prints the `notarytool log` command; real-signature QA needs a Developer ID (Known limit 1); the ad-hoc DMG opens with right-click → Open |
| DF6 `README.md:155` make targets list | "`bundle`, `perf`, `sign`, `notarize`, `helper-install`, …" | "`bundle`, `perf`, `sign`, `notarize`, `dmg`, `release`, `release-adhoc`, `helper-install`, …" |
| DF7 `Makefile` help of `sign` / `notarize` | "codesign the bundle with the Developer ID identity, hardened runtime and entitlements, inside-out" / "Submit the signed bundle with xcrun notarytool (keychain profile), wait, then staple" | "codesign every Mach-O and #! script in the bundle, then the bundle, with the Developer ID identity and hardened runtime (packaging/sign.sh)" / "Submit the signed bundle (or a DMG) with xcrun notarytool (keychain profile), wait, staple only when Accepted" |
| DF8 `packaging/sign.sh:1-5`, `notarize.sh:1-5` header comments | "signs the bundle … inside-out (the Helper, then the app)" / "submits the signed bundle" | the new usage, the G1 kinds, the exits (rewritten with the scripts) |
| DF9 `crates/agent/tests/bundle_check.rs:1-3` module doc | "`packaging/check-bundle.sh` against fake bundles … `cc`" | same, plus "fixture code in `support/packaging.rs`" |

## Step-by-Step Instructions

1. `crates/agent/tests/support/packaging.rs`: move the fixture code from `bundle_check.rs`; run `bundle_check` (green, unchanged).
2. `release_check.rs` RC-A1 + `packaging/app-meta.sh`; `bundle.sh` uses it.
3. `packaging/lib.sh` (G1 walk, `cd_flags`).
4. RC-S1..S5 (red) → `sign.sh` rewrite (green); P1, P2, P3 probes.
5. RC-D1..D3 (red) → `dmg.sh`.
6. RC-N2, RC-N3 (red) → `notarize.sh`.
7. RC-C0..C3 (red) → `check-release.sh`.
8. RC-R1, RC-M1..M4 (red) → `release.sh`, Makefile targets.
9. Docs DF3–DF9.
10. Runs (quick): `make tools-up`; `make x CMD="cargo fmt --all --check && cargo clippy -p agent --all-targets --all-features --locked -- -D warnings && cargo nextest run -p agent --all-features --locked -E 'binary(release_check) | binary(bundle_check)'"`; `bash -n` + `shellcheck` (if installed) on the new scripts; `make security`; probe `make release-adhoc` (P-R); RC-C1 twice (P12); `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G7 each have mechanism, invariant, threat line, allow-list, default branch with its exit and test row; G1's unknown-kind test uses bytes written in the test (`\x00OCUI-TEST-KIND\n`), G3's a status string defined in the test. §8b N/A (not security_sensitive). |
| 2 Kinds | pass | G1 table is the closed kind list with "anything else → refused"; kinds the task names: Mach-O (Helper, 031 binary/dylibs), scripts (025 wrapper, 031 vpnc-script) — rows `macho`, `script`; 031's `etc/` data → `data`; nested bundles (none named) → refused (KL4). Searched `grep -n "Contents/" 031-*.md` → `Contents/Helpers/openconnect/` (plain dirs). Notary statuses: only `Accepted` passes. |
| 3 Locks | N/A — no lock, no shared rows; concurrent runs in one checkout are KL5 |
| 4 Tests | pass | every AC (5), §8 item (2 + KL), §9b item (3), §13 line (5) has a row; error outcomes (rejected, submit failure, staple failure, sign failure) RC-N2/RC-M3; §13.5 N/A with KL1. |
| 5 Known limits | pass | KL1–9; the unverified constant (notarytool JSON) KL2; uncovered kinds KL3/KL4; uncovered siblings (bundle-id.sh KL7, 031/034 KL8); DF2 asks the orchestrator to add them to §8. |
| 6 Siblings | pass | `grep -rln "codesign" packaging scripts Makefile` → `bundle.sh` (ad-hoc), `sign.sh`, `check-bundle.sh`, `Makefile` (help text); `grep -rln "cargo metadata" packaging scripts` → `bundle.sh`, `bundle-id.sh`, `scripts/app-related.mjs` (crate graph, a different read), `scripts/tests/it-workspace.test.mjs` (its test); `grep -rln "make release\|check-release" docs/03-backlog/tasks` → 031, 034 — all in _Siblings_. |
| 7 Doc fixes | pass | searches: `grep -rn "make sign\|make notarize\|sign\.sh\|notarize\.sh\|make release\|make dmg" --include='*.md'` (README:123-124, app.md:36/143-145, task docs 028/031/034), `grep -n "sign\|notarize" Makefile` (help strings), script headers — DF1–DF9. 031/034 describe 028's targets as planned (no change). `.keel/base/…/app.md` is keel's base copy, not edited. |
| 8 Outbound order | pass | _Outbound order_: every local check before the first submit; each provider outcome has a row (RC-N2, RC-M3); no job waits. |
| 9 Stale text | pass | no open decision; round 1; tests are Rust/nextest like `bundle_check.rs`; no contract (project has none). |
