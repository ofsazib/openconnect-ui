# 029 — development plan

Task: [Desktop] Install and update the Helper from the app with an admin prompt · branch
`task/029-install-and-update-the-helper-from-the-app-with-an-admin-prompt` · run: quick ·
security_sensitive · plan review: yes · base `origin/dev` 862d17c (+ c51de3b, the start commit).

## Decisions for plan review

The task doc leaves these open, or the code forces a choice. _Built_ is what the build does unless
plan review rules otherwise. Each one that changes a task-doc sentence has a _Doc fixes_ row.

| #   | Question | Built | Alternative | Where it bites |
| --- | --- | --- | --- | --- |
| D1  | Installed Helper path: §2 says `/Library/PrivilegedHelperTools/<bundle id>/helper` | Keep today's `<prefix>/Library/PrivilegedHelperTools/<bundle id>.helper` (the path `helper-install.sh`, the plist, `make helper-install`, README and 031's copy root `<bundle id>/` already use) | Move it into `<bundle id>/helper` | `<bundle id>/` is the copy root whose uninstall refuses unknown entries (`remove_copy`, "left in place"); the copy check (031) walks it. Moving the binary there changes 031's layout and the uninstall rule for no gain. One install path (§9b) |
| D2  | "Its `Hello` version": `Hello` carries only the protocol version (`PROTOCOL_VERSION` = 2) | The check is the existing `helper_client::ping` (`Hello` + `Ping`, `HANDSHAKE_DEADLINE`): `Pong{helper_version}` ≠ the Agent's `CARGO_PKG_VERSION` → outdated; `Hello` refused `UnsupportedVersion` → outdated (version unknown) | Add the Helper version to `Reply::Hello` | A wire change needs a protocol bump (every old Helper then fails `Hello`, which is the outdated case anyway). `Ping` already returns the build version |
| D3  | Health kinds beyond missing / outdated / ok | Closed list `HelperHealth`: `Checking` (no answer yet), `Missing` (`ClientError::NotRunning`: XPC connection invalid before any reply), `Outdated{helper: Option<Version>}`, `Ok(Version)`, `NotResponding` (`TimedOut`, `Closed`, `Io`, `BadReply`, `Refused(code ≠ UnsupportedVersion)`) | Fold `NotResponding` into `Missing` | A registered job that crashes (XPC `Interrupted` → `Closed`) is not "missing"; offering `Install…` there is a reinstall, so Settings offers `Install…` + `Remove…` for `NotResponding`; the tray shows nothing new for it (status stays `Helper not running`) |
| D4  | Which health disables Connect | Every model path that starts a user Connect checks one predicate, `UiModel::connect_allowed()` (= the existing rules and `!helper.blocks_connect()`, which is `true` while health is `Missing` or `Outdated` or an op runs): the view's Profile-item enabled rule (so `on_click`, `on_hotkey`, `on_launch_connect` and the trust flow's `TrustEffect::Connect`, which the controller runs as `on_click`) and `begin_prompt_connect` (the password prompt's `Connect`; plan fix F1). `Checking` and `NotResponding` add no rule (the existing `Starting` / `Down` link rules already disable them). Disconnect / Cancel reconnect items stay as today | Disable on every health but `Ok` | Every existing menu test runs with no check (health `Checking`); a check that times out once must not freeze a working Tunnel's menu |
| D5  | Where the bundled scripts live and their argv | `Contents/Resources/helper/install.sh <uid>` and `Contents/Resources/helper/uninstall.sh` (no argument) are thin wrappers (`packaging/app-helper-install.sh`, `packaging/app-helper-uninstall.sh`) that derive the app from their own location, read `CFBundleIdentifier` with `/usr/bin/plutil`, and exec the bundled copy of `packaging/helper-install.sh` (`Contents/Resources/helper/helper-install.sh`) with `--bundle-id`, `--helper-bin <app>/Contents/MacOS/helper`, `--openconnect-dir <app>/Contents/Helpers/openconnect` and (install) `--allowed-uid <uid>` | Let the Agent pass every option | AC 2 / AC 7: the script path and the UID are the only values from the Agent; everything else comes from the bundle (Known limit 1) |
| D6  | `helper-install.sh` as root under `do shell script … with administrator privileges` has no `SUDO_UID` | New option `--allowed-uid <uid>` (install only; `valid_uid`); as root it is used and `SUDO_UID` is ignored; as non-root it must equal the caller's uid (else exit 2). Without it, today's rule (`SUDO_UID` as root, own uid as user) | Pass it through the environment | Env from the Agent would be a second channel into the root run; argv is fixed and visible |
| D7  | `helper-install.sh` refuses app paths with a space (`valid_abs_path`: `[A-Za-z0-9._/-]`), but the app is `OpenConnect UI.app` | `--helper-bin` and `--openconnect-dir` use a new `valid_src_path`: absolute, not `/`, ≤ 900 bytes, no byte 0x00–0x1f or 0x7f, no empty, `.` or `..` component; any other byte (space, `'`, `"`, `\`, `$`, `(`) passes and is only ever expanded inside double quotes. `--prefix` keeps `valid_abs_path` | Copy the bundle to a temp dir first | The bundled source paths are data, never re-parsed by a shell; §8 "spaces or quotes → quoted correctly" |
| D8  | How the failure is shown (AC 6 "shows 'Helper install failed' with the exit code") | No dialog. A disabled tray item `helper_note` `Helper install failed (exit <n>)` (`Helper removal failed (exit <n>)` for Remove) after the install item, and the same text as the Settings Helper row's note; both clear on the next op request or on health `Ok` | An `NSAlert` | Cancel shows nothing (AC 6); an alert would block the main thread like the Quit question |
| D9  | Missing state's status line | `Down` + health `Missing` → icon `Error`, status `Install the Helper to connect` (the disabled label of §4c is the status line), then `Install Helper…` | Keep `Helper not running` and add a second disabled label | One disabled label, as §4c lists |
| D10 | Settings Helper row placement | Drawn above the tab bar (both tabs) by a new `settings_view::helper_row(ui, &HelperRowView) -> Option<HelperOp>`; its clicks go to the controller as `UiMsg::HelperRequest(op)`, not through `SettingsState` (whose filter tables don't change) | A `SettingsMsg::Helper` variant in every filter table | The row reads the one install model (`UiModel`), so the tray and Settings can never disagree |
| D11 | The admin prompt's text | AppleScript `with prompt` constants: install/update `OpenConnect UI needs to install its Helper. Updating stops a VPN connection that is up.`; remove `OpenConnect UI needs to remove its Helper. A VPN connection that is up stops.` | No custom prompt | §8 "the dialog text says so" |
| D12 | Reconnect after install | After an op ends `Done`, the controller re-runs the check and nudges the subscription loop: `TokioSleeper` gains `nudge: watch::Receiver<u64>`; a change ends the current backoff sleep early (returns `true`) | Wait for the backoff (up to 30 s) | After 5 failed attempts the next one is 30 s away |
| D13 | Remove and the kill switch (§9b 032) | Superseded in Fix Round 2 (sec F1): `HelperOp::Remove` sends the Helper nothing; the uninstall script's `release_kill_switch` flushes the anchor and releases the token after bootout | (round 1 built: `kill_switch_off_task` first) | a cancelled, refused or failed Remove must leave the kill switch as it was (AC 6) |

## Architecture & Design

### Core (`ocui-core`, OS-neutral) — new module `helper_setup/`

- `helper_setup/mod.rs`
  - `HelperOp` (closed: `Install`, `Update`, `Remove`) and `ScriptKind` (closed: `Install`, `Uninstall`; `Install` and `Update` → `ScriptKind::Install`); `ScriptKind::file_name()` → `install.sh` / `uninstall.sh`.
  - `HelperHealth` (D3) and `check_health(result: Result<Version, CheckError>, app: Version) -> HelperHealth`, where `CheckError` is the core mirror of the Agent's `ClientError` kinds (`NotRunning`, `UnsupportedVersion`, `Other`): an exhaustive `match` whose last arm (`Other`) gives `NotResponding`.
  - `InstallOutcome` (closed): `Done`, `Cancelled`, `Failed(FailCode)`, `Refused(Refusal)`; `FailCode(i32)`; `Refusal` (closed): `NotBundled`, `OutsideBundle`, `ControlChar`, `NotUtf8`, `TooLong`, `NotRegularFile`, `OsascriptUnpinned`, `BadUid` (`getuid()` is 0 or 4294967295), `Spawn`. `Debug`/`Display` carry no path.
  - `HelperSetup` state machine: `health`, `running: Option<HelperOp>`, `failure: Option<(HelperOp, FailCode)>`. Methods: `on_check(HelperHealth)`, `request(op) -> Option<SetupEffect>` (allowed table below; default arm → `None`), `on_done(op, InstallOutcome) -> Vec<SetupEffect>`; `blocks_connect()`; `menu_items() -> Vec<ItemSpec>`; `row() -> HelperRowView`.
  - `SetupEffect` (closed): `Run(HelperOp)`, `Check`, `Nudge`.
  - Allowed requests (closed table; every other (health, op) pair and any request while `running` → `None`):

    | health | Install | Update | Remove |
    | --- | --- | --- | --- |
    | `Missing` | yes | — | — |
    | `NotResponding` | yes | — | yes |
    | `Outdated` | — | yes | yes |
    | `Ok` | — | — | yes |
    | `Checking` | — | — | — |

  - `on_done` (closed): `Done` → running cleared, failure cleared, `[Check, Nudge]`; `Cancelled` → running cleared, health unchanged, no effect; `Failed(c)` → failure = (op, c), `[Check]`; `Refused(_)` → failure = (op, `FailCode(-1)`), no check. An `on_done` for an op other than the running one is ignored.
- `helper_setup/applescript.rs` (the guard, by construction):
  - `AllowedUid(u32)`: `AllowedUid::new(u32) -> Option<Self>` accepts 1..=4_294_967_294 (the script's `valid_uid`); `Display` writes decimal digits only. No `FromStr`: a non-numeric UID cannot be built.
  - `CheckedScript { kind, path: String }`: only built by `CheckedScript::new(kind, bundle_real: &Path, script_real: &Path) -> Result<Self, Refusal>`. Passes only when `script_real` equals, component by component, `bundle_real` + `Contents` + `Resources` + `helper` + `kind.file_name()`, both absolute with only `Normal` components after the root; then the bytes: UTF-8 (`NotUtf8`), ≤ 900 bytes (`TooLong`; the script's `valid_src_path` limit), no 0x00–0x1f / 0x7f (`ControlChar`). Every other shape → `OutsideBundle` (the default branch).
  - `admin_argv(script: &CheckedScript, args: ScriptArgs) -> AdminArgv`; `AdminArgv` (private field, built only here; `as_slice() -> &[String; 3]`) = `["/usr/bin/osascript", "-e", text]`; `text` = `do shell script "<as_literal(sh)>" with prompt "<PROMPT>" with administrator privileges`, `sh` = `/bin/bash <sh_quote(path)>` plus ` <sh_quote(uid)>` for `ScriptKind::Install`. `sh_quote(s)` = `'` + `s` with each `'` → `'\''` + `'`; `as_literal(s)` = `\` → `\\`, then `"` → `\"`. `ScriptArgs` (closed): `Install(AllowedUid)` / `Uninstall`; `admin_argv` refuses (returns `Err(OutsideBundle)`) a `CheckedScript` whose kind doesn't match the `ScriptArgs` variant.
- `helper_setup/osascript.rs`: `map_outcome(exit: Option<i32>, stderr: &[u8]) -> InstallOutcome`: exit `Some(0)` → `Done`; else the last non-empty line of `stderr` (lossy UTF-8, at most the last 64 KiB) ending in `(<-?digits>)`: `-128` → `Cancelled`; another number `n` → `Failed(FailCode(n))`; no number → `Failed(FailCode(exit.unwrap_or(-1)))`. The stderr text is never stored, logged or shown.
- `HelperInstaller` port (`helper_setup::HelperInstaller: Send + Sync`, all blocking; the caller runs them on the blocking pool): `locate(&self, kind: ScriptKind) -> Result<CheckedScript, Refusal>` (the OS part of G1: exe, bundle, realpath, regular file), `uid(&self) -> Option<AllowedUid>` (`getuid()`), `run(&self, argv: &AdminArgv) -> InstallOutcome` (pin check of argv[0], spawn, `map_outcome`). The runtime's `install_task` does `locate` → `uid` → `admin_argv` (core) → `run`, so the fake sees the exact argv (§13 AC 2). A test fake `RecordingInstaller` (Agent test support) builds its `CheckedScript` with `CheckedScript::new` over a temp layout and records each `AdminArgv`.
- `ui_model`: `UiModel` gains `helper: HelperSetup` and `on_helper_check`, `on_helper_request(op, now) -> Vec<Effect>`, `on_helper_done(op, outcome) -> Vec<Effect>`, `helper_row()`. `MenuId` gains `HelperAction` (`helper_action`) and `HelperNote` (`helper_note`). `Effect` gains `HelperOp(HelperOp)`, `CheckHelper`, `NudgeLink`. View: the D9 status row; `helper_action` after the status line (`Install Helper…` for `Missing`, `Update Helper…` for `Outdated`, `Installing…` / `Updating…` / `Removing…` disabled while running; `Remove` is not in the tray); `helper_note` after it while a failure is set; Profile items that would connect disabled while `helper.blocks_connect()` (D4); `begin_prompt_connect` returns `None` while `helper.blocks_connect()` (the controller's existing `prompt_connect` then runs `on_start_refused`: the prompt closes with `StartRefused`, nothing is sent; plan fix F1). `on_click(HelperAction)` → `on_helper_request(op for health)`.

### Agent (`crates/agent`)

- `platform/helper_install.rs` (`#[forbid(unsafe_code)]`, macOS): `MacHelperInstaller` implements the port. `locate`: `std::env::current_exe()` → app root = the third ancestor when the parents are `MacOS` and `Contents` and the root's name ends `.app` (else `Refused(NotBundled)`); `fs::canonicalize` the root and `<root>/Contents/Resources/helper/<file>`; `CheckedScript::new`; `symlink_metadata` regular file (else `NotRegularFile`). `uid`: `AllowedUid::new(nix::unistd::getuid().as_raw())` (`None` → `install_task` gives `Refused(BadUid)`). `run`: `ocui_core::openconnect::check_pinned_path(argv[0], 0, has_acl)` (else `OsascriptUnpinned`); `Command::new(argv[0]).args(&argv[1..])`, `env_clear()`, `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, stdin and stdout null, stderr piped (read through `take(64 KiB)`, the rest drained); spawn error → `Refused(Spawn)`; then `map_outcome`. A `#[cfg(test)]` constructor `with(exe, osascript)` swaps the exe and the program for the module's own tests only.
- `runtime/helper_check.rs`: `check_task(helper, sink)`: `ping(&helper, HANDSHAKE_DEADLINE)` → `CheckError` mapping → `UiMsg::HelperChecked(Result<Version, CheckError>)`. `install_task(installer, helper, op, sink)`: for `Remove`, `kill_switch_off_task` first; then on `spawn_blocking`: `locate` → `uid` → `admin_argv` → `run` (a refusal at any step returns `Refused(_)` with no `run` call) → `UiMsg::HelperOpDone(op, outcome)`.
- `runtime/helper_client.rs`: `TokioSleeper.nudge` (D12).
- `runtime/mod.rs` `UiMsg`: `HelperChecked(..)`, `HelperOpDone(HelperOp, InstallOutcome)`, `HelperRequest(HelperOp)`.
- `ui/controller.rs`: `ControllerDeps.helper_setup: Option<HelperSetupDeps { installer: Arc<dyn HelperInstaller>, app_version: Version }>` (`None` in the 10 existing flow tests: no check runs and the model stays `Checking`; `Some` in `tray::run` and the new tests). Starts one check at `new`; triggers another on `HelperDown`, on the first `State` after a `HelperDown`, and on `Effect::CheckHelper`; one check in flight, a trigger meanwhile sets one rerun. `Effect::HelperOp` spawns `install_task` on the runtime; `Effect::NudgeLink` bumps the nudge sender. Quit never waits for an op (the osascript child is not killed).
- `ui/settings_view.rs`: `helper_row`; `ui/tray.rs` `draw_settings` calls it before `draw` and dispatches `UiMsg::HelperRequest`.

### Packaging

- `packaging/app-helper-install.sh`, `packaging/app-helper-uninstall.sh` (D5); `packaging/helper-install.sh`: `--allowed-uid` (D6), `valid_src_path` (D7), header updated.
- `packaging/bundle.sh`: copies the three scripts to `Contents/Resources/helper/` (`install.sh`, `uninstall.sh`, `helper-install.sh`), mode 0755; `packaging/check-bundle.sh`: each is a regular file (not a symlink), mode 0755, byte-equal to its `packaging/` source.

### Threads

| piece | thread |
| --- | --- |
| `HelperSetup`, `UiModel`, controller, tray, Settings row | main (UI) |
| `check_task`, `install_task`, `kill_switch_off_task` | tokio runtime |
| `MacHelperInstaller::run` (osascript child, the admin prompt) | tokio blocking pool (`spawn_blocking`) |
| results | `UiMsg` through the `UiSink` |

### IPC

No new Helper command. The check uses the existing `Hello` + `Ping`; Remove uses the existing `KillSwitchOff`.

## Guards

| guard | mechanism | invariant | threat line | closed allow-list (passes) | default branch (refuses) |
| --- | --- | --- | --- | --- | --- |
| G1 What reaches the root install (§8b) | by construction: `admin_argv` takes only `CheckedScript` + `ScriptArgs`; `CheckedScript` has one constructor; `AllowedUid` has no text parser | `osascript` gets exactly 3 argv elements; the AppleScript's shell command is `/bin/bash`, the realpath of the bundled script, and (install) the decimal uid, each single-quoted | Argument / AppleScript / shell injection through the app path or uid. Not: a modified bundle the user approves (Known limit 1), TOCTOU between the realpath check and osascript's open (same limit) | script path == `realpath(app)/Contents/Resources/helper/{install.sh,uninstall.sh}` exactly, UTF-8, ≤ 900 bytes, no control byte; uid 1..=4294967294 | `CheckedScript::new` last arm → `Refusal::OutsideBundle` (test T-G1d with a path shape defined in the test); `AllowedUid::new` → `None` |
| G2 Script-side input | parsed checks in `helper-install.sh` (`valid_uid`, `valid_src_path`, `valid_bundle_id`) and the wrappers' argc check | the root script acts only on a validated uid, bundle id and source paths | a wrapper or script run by hand with crafted args | `valid_uid` 1..4294967294; `valid_src_path` (D7); wrappers: install exactly 1 arg, uninstall 0 | exit 2 before any change (existing `refuse`) |
| G3 One op at a time | `HelperSetup.running` + the request table | at most one `Run` effect until its `on_done` | double clicks; tray + Settings at once | the table cells marked yes, while nothing runs | `request` default arm → `None` |
| G4 osascript is the pinned system binary | `check_pinned_path("/usr/bin/osascript", 0, …)` | the Agent runs only the root-owned, non-writable `/usr/bin/osascript` | a replaced program | that one path | `Refused(OsascriptUnpinned)`, nothing spawned |
| G5 No stderr text leaves `map_outcome` | by construction: `InstallOutcome` holds only an `i32` | logs, menu and Settings show only the code | another user's paths in script stderr (AC 6) | exit code / trailing `(n)` | no number → osascript's exit status |

## Test Table

Status: `pass` at 6c426d7 (round 1 build, `029-log-imp-r1.md` _Commands run_). Core tests: `crates/core/src/helper_setup/tests.rs` (`HS-`), `applescript_tests.rs` (`AS-`); `ui_model/helper_tests.rs` (`UM-`); Agent: `platform/helper_install.rs` tests (`PI-`, macOS), `tests/helper_setup_flow.rs` (`CF-`), `settings_view.rs` tests (`SV-`); script: `crates/helper/tests/install_script.rs` (`SC-`); `crates/agent/tests/bundle_check.rs` (`BC-`).

| source | test | red / green assertion | status |
| --- | --- | --- | --- |
| AC 1, §13 AC 1 | UM-missing-menu | `on_helper_down`, `on_helper_check(Missing)` → view: status `Install the Helper to connect`, icon `Error`, item `helper_action` `Install Helper…` enabled, every Profile item disabled | pass |
| AC 1 (Up but Missing impossible; Up + Outdated) | UM-outdated-blocks-connect | link `Up(Idle)` + `Outdated(Some(0.0.9))` → Profile items disabled, `Update Helper…` enabled; `Ok` → Profile items enabled | pass |
| AC 2, §13 AC 2 | CF-install-argv | controller + `RecordingInstaller` (temp bundle `<tmp>/My App.app`, uid 501): `Install Helper…` click → the fake's `run` gets exactly one argv, == `["/usr/bin/osascript", "-e", <text written out by hand in the test for that path and uid>]` (3 elements); red: a 4th element or a different text fails | pass |
| AC 2 | PI-argv | platform: `MacHelperInstaller::with(exe in a temp bundle, stub osascript)` → the stub's recorded argv after argv[0] == `["-e", <same text>]` | pass |
| AC 2 | CF-install-enables-connect | fake installer `Done` → controller runs a check (fake Helper answers `Pong{app version}`) → `Ok`; menu Profile items enabled once the link is `Up`; nudge observed (subscription reattempts before its backoff) | pass |
| AC 2 | UM-request-effects | `Missing` + click `helper_action` → `[Effect::HelperOp(Install)]`; item becomes `Installing…` disabled | pass |
| AC 3, §13 AC 3 | SC-allowed-uid-plist | `helper-install.sh install --allowed-uid <getuid> --prefix <tmp>` (stub `id -u` → 0, no `SUDO_UID`) → plist `ProgramArguments` == `[<bin>, --allowed-uid, <getuid>]`; with `SUDO_UID=<other>` set too → still `<getuid>` | pass |
| AC 3 | SC-wrapper-forwards-uid | fake bundle `<tmp>/A B'"$(x).app` with a recording stub `helper-install.sh` → `install.sh 501` records exactly `install --bundle-id <plist id> --helper-bin <app>/Contents/MacOS/helper --openconnect-dir <app>/Contents/Helpers/openconnect --allowed-uid 501` | pass |
| AC 3 | PI-uid-is-getuid | `MacHelperInstaller` builds argv whose uid word == `nix::unistd::getuid()` | pass |
| AC 3 / D6 | SC-allowed-uid-refused | `--allowed-uid` `0`, `4294967295`, `12a`, `` (empty), repeated, with `uninstall`; as non-root a uid ≠ own → each exit 2, tree unchanged | pass |
| AC 4, §13 AC 4 | UM-mismatch-update | `on_helper_check(Outdated(Some(v)))` → `Update Helper…`; click → `HelperOp(Update)` | pass |
| AC 4 | SC-update-replaces | install with Helper A + OC tree A under prefix, then install with Helper B + OC tree B → `<bin>` bytes == B, copy manifest lists B's hashes, A's extra lib gone; job booted out then bootstrapped (stub log order) | pass |
| AC 4 / D2 | HS-check-mapping | `check_health`: `Ok(app)` → `Ok`; `Ok(other)` → `Outdated(Some)`; `UnsupportedVersion` → `Outdated(None)`; `NotRunning` → `Missing`; `Other` → `NotResponding` | pass |
| AC 4 / D2 | CF-version-mismatch | fake Helper answers `Pong{0.0.1}` → menu shows `Update Helper…`, Profile items disabled; `Hello` refused `UnsupportedVersion` → same | pass |
| AC 5, §13 AC 5 | SC-uninstall-leaves-nothing | the real `helper-install.sh uninstall --prefix <tmp>` after an install (the wrapper's argv is SC-wrapper-uninstall-argv): no plist, no Helper, no `<id>/` copy dir, no socket dir, no kill-switch state file; stub `launchctl print system/<id>.helper` exits 113 after; red: a planted `<id>/openconnect/` left → test fails | pass |
| AC 5 | SC-wrapper-uninstall-argv | `uninstall.sh` records exactly `uninstall --bundle-id <id>`; `uninstall.sh x` → exit 2, stub not run | pass |
| AC 5 / §9b 032 | CF-remove-runs-uninstall (`remove_runs_uninstall_without_kill_switch_off`) | Settings `Remove` → the fake installer runs `uninstall.sh` once; the fake Helper records 0 `KillSwitchOff` at the run and after it | pass |
| sec F1 | `rev_remove_not_done_keeps_kill_switch` (helper_setup_flow) | Remove ending `Cancelled`, `Refused(NotBundled)`, `Refused(OutsideBundle)`, `Refused(OsascriptUnpinned)`, `Failed(2)`, `Done` → 0 `KillSwitchOff` frames each (red on round 1: 1 each) | pass |
| AC 6, §13 AC 6 | HS-cancel-maps | `map_outcome(Some(1), b"0:52: execution error: User canceled. (-128)\n")` → `Cancelled`; then model: health unchanged, no `helper_note`, no effect | pass |
| AC 6 | HS-fail-maps | `map_outcome(Some(1), b"…/Users/other/x: … (3)\n")` → `Failed(FailCode(3))`; `Some(0)` → `Done`; no trailing number → `Failed(FailCode(1))`; `None` (signal) → `Failed(FailCode(-1))`; `(-60005)` → `Failed(-60005)` | pass |
| AC 6 | UM-fail-note | `on_helper_done(Install, Failed(3))` → item `helper_note` `Helper install failed (exit 3)`; Remove → `Helper removal failed (exit 3)`; next request clears it | pass |
| AC 6 | CF-fail-no-stderr | `capture_logs()` around a fake installer `Failed(3)` whose test stderr held `/Users/other`: no log line or view text contains `/Users/` | pass |
| AC 7, §8b, §13 AC 7 | AS-outside-bundle | `CheckedScript::new` with: a script under another dir (`/tmp/x/install.sh`), a sibling app's same layout, `…/helper/../../../../x`, `…/helper/./install.sh`, the wrong kind's file, a relative path, a test-defined odd shape (`<bundle>/Contents/Resources/helper/install.sh/extra`) → each `OutsideBundle` | pass |
| AC 7, §8b symlink out | PI-symlink-out | temp bundle whose `Resources/helper/install.sh` is a symlink to `<tmp>/evil.sh`; and one whose `helper` dir is a symlink out → `Refused(OutsideBundle)`, stub osascript never run (its log absent) | pass |
| §8b special chars | AS-quoting-roundtrip | for app paths containing each of: space, `'`, `"`, `\`, `$(id)`, `` ` ``, `;`, non-ASCII `é` → the test's own AppleScript-literal decoder + sh word splitter (written in the test) parse `admin_argv[2]` back to exactly `["/bin/bash", path, uid]`; proptest over printable strings too | pass |
| §8b special chars (real) | PI-osascript-real-quoting | macOS: run the real `/usr/bin/osascript -e` with the built text minus the constant ` with administrator privileges` suffix (string op in the test) on a temp script at a path with each special char that writes `$1`,`$2` to a file, the child started with the same cleared environment as `run` (`PATH` only) → bytes equal path / uid | pass |
| §8b newline / control | AS-control-refused | path with `\n`, `\r`, `\t`, 0x00, 0x7f → `ControlChar`; 901-byte path → `TooLong`; 900 → passes; non-UTF-8 → `NotUtf8` | pass |
| §8b non-numeric uid | AS-uid-bounds | `AllowedUid::new(0)`, `(u32::MAX)` → `None`; `1`, `4294967294` → `Some`, `Display` all ASCII digits. A non-numeric uid can't be built in Rust (`u32` input, no text parser: by construction); the script side refuses `12a` (SC-allowed-uid-refused) | pass |
| G1 kind mismatch | AS-kind-mismatch | `admin_argv(<Uninstall script>, Install(uid))` and the reverse → `Err(OutsideBundle)` | pass |
| §8b default branch | AS-default-refuses | a `PathBuf` built in the test from components no detector lists (`<bundle>/Contents/Resources/helper/install.sh.evil`) → `OutsideBundle` | pass |
| §8 spaces / quotes | SC-src-path-quoting | `helper-install.sh install --helper-bin "<tmp>/A B'\"\$(x)/helper" --openconnect-dir "<tmp>/A B'…/openconnect" --prefix …` → exit 0, installed; `valid_src_path` refuses a newline, `..`, relative, `/` → exit 2 | pass |
| §8 update while Tunnel up | AS-prompt-text | `admin_argv` text contains `with prompt "OpenConnect UI needs to install its Helper. Updating stops a VPN connection that is up."` | pass |
| §8 two clicks | UM-second-click-ignored | `Missing` + two `helper_action` clicks → one `HelperOp` effect | pass |
| §13 state: missing / Install → Installing → ok | UM-state-install | `Missing` → request → running `Install` (view `Installing…`) → `Done` → `[CheckHelper, NudgeLink]` → `on_helper_check(Ok)` → no helper item | pass |
| §13 state: Installing / Install | UM-state-pending-install | running + `on_helper_request(Install)` → `[]` | pass |
| §13 state: ok / mismatch | UM-state-ok-outdated | `Ok` → `on_helper_check(Outdated)` → `Update Helper…` | pass |
| §13 state: outdated / Update | UM-state-update | `Outdated` → Update → `Done` → check `Ok` | pass |
| §13 state: ok / Remove | UM-state-remove | `Ok` → Remove → `Done` → check `Missing` | pass |
| §13 state: Installing / cancelled | UM-state-cancel | running Install from `Missing` → `Cancelled` → health `Missing`, item `Install Helper…` enabled, no note | pass |
| §13 state matrix (whole table) | HS-request-table | parametrized over 5 healths × 3 ops × {idle, running}: effect iff the table says yes and idle | pass |
| §13 concurrency | CF-tray-and-settings-once | two threads gated by a `Barrier` send `UiMsg::Menu("helper_action")` and `UiMsg::HelperRequest(Install)` into the sink while the fake installer holds its first call on a gate; controller drains both → fake installer call count == 1 after release | pass |
| §13 UI thread | CF-stalled-installer | fake installer blocks on a gate; `controller.handle` of the request returns within 50 ms; a following `Menu("settings")` and `Tick` are handled while it is stalled; view shows `Installing…` | pass |
| §13 secret types | N/A — no secret-holding type is added; AS/PI tests assert argv holds only path and uid | N/A — none added | N/A — no secret type added |
| OS state: app quit during install | CF-quit-while-installing | stalled installer; `Menu("quit")` with no Tunnel → `Control` exit returned without waiting for the installer | pass |
| OS state: next launch detects | CF-start-check | controller `new` with `Some(setup)` → fake Helper sees `Hello`,`Ping`; menu reflects the result | pass |
| OS state: second instance | N/A — 037 keeps one instance; no code here | N/A | N/A — task 037 |
| G4 | PI-osascript-pinned | `check_pinned_path` on a test-made writable stub → `Refused(OsascriptUnpinned)`, stub not run (cfg(test) constructor) | pass |
| not bundled | PI-not-bundled | exe `<tmp>/target/debug/agent` → `Refused(NotBundled)`; `<tmp>/X/Contents/MacOS/agent` (no `.app`) → `NotBundled` | pass |
| Accessibility §4c | SV-helper-row-labels | kittest: row label `Helper: Not installed`; buttons `Install…` / `Update…` / `Remove…` with AccessKit labels equal to their text, reachable by Tab in order | pass |
| Settings states | SV-helper-row-states | `HelperRowView` for each health and running op → status text `Installed, version x` / `Not installed` / `Outdated (x, app y)` / `Outdated (unknown, app y)` / `Not responding` / `Checking…` / `Installing…` / `Updating…` / `Removing…`; buttons per the request table; disabled while running | pass |
| §9b 002 one install path | SC-make-recipe-unchanged | existing `make helper-install` recipe test still passes (no `--allowed-uid`, `SUDO_UID` path) | pass |
| NFR-PKG-001 bundle | BC-scripts-bundled | `check-bundle.sh` on a fixture app: missing script, symlink, mode 0644, bytes differ → each fails with its message; correct → passes | pass |
| D12 nudge | CF-nudge-ends-backoff | built inside `install_from_missing_to_connect` (helper_setup_flow): a 60 s backoff unit; after `Done` the nudged subscription delivers `State` within the 10 s wait | pass |
| probe: stale op result | HS-stale-done | running `Update`; `on_done(Install, Done)` → ignored (running kept, no effect) | pass |
| probe: check while running | HS-check-while-running | running `Install`; `on_check(Ok)` → health `Ok`, running kept, item `Installing…` disabled | pass |
| probe: stderr flood | PI-stderr-bounded | stub osascript writes 1 MiB then `… (4)` and exits 1 → `Failed(FailCode(4))`, no hang | pass |
| probe: env injection | PI-env-cleared | stub osascript records its environment → exactly `PATH=/usr/bin:/bin:/usr/sbin:/sbin` | pass |
| F1 class: every model Connect entry | UM-connect-entries-gated | parametrized table: entries {`on_click(Profile)`, `on_hotkey` (Default Profile set), `on_launch_connect`, `begin_prompt_connect`, `on_click` as the trust flow's `TrustEffect::Connect` runs it} × blocking states {`Missing`, `Outdated(Some)`, `Outdated(None)`, running `Install`, `Update`, `Remove` (from `Ok`)} with link `Up(Idle)` → no `Effect::Connect` / `None`, pending click unchanged; red control rows: each entry with `Ok`, `Checking` and `NotResponding` → a `Connect` / `Some` | pass |
| F1 prompt submit while Remove runs | CF-prompt-submit-while-remove | Helper `Ok`, password prompt open for P1, Settings `Remove…` (fake installer held on a gate) → prompt `Connect` → fake Helper records no `Connect` frame, the prompt closes (`StartRefused`), the fake installer still holds exactly one call | pass |
| F1 trust accept while Missing | CF-trust-accept-while-missing | trust flow open with a probed pin; a check reports `Missing`; `Trust` accept → the pin is stored (Settings worker `Pin` job), then `TrustEffect::Connect` → no `Connect` / `ProbeFingerprint` frame at the fake Helper, logged `trusted_connect` and nothing else | pass |
| sibling: hotkey while Missing | UM-hotkey-blocked | `Missing` + Default Profile + `on_hotkey` → no `Connect` effect | pass |
| D3 not responding | UM-not-responding | `NotResponding` → tray adds no helper item; Settings offers `Install…` and `Remove…` | pass |
| Validate at the boundary | AS-* / SC-* above | — | pass |
| No personal data in logs | CF-fail-no-stderr; log lines `helper_check{health}`, `helper_op{op,outcome,code}` only | — | pass |
| Helper command set | N/A — no Helper command added or changed | N/A | N/A — no new command |
| Deny by default | N/A — no new route; the only new entry points are UI clicks gated by the request table (HS-request-table) | — | N/A — single-user desktop, no roles |
| Roles | N/A — one local user, no roles | — | N/A — no roles |
| `make security` | run after the build | gitleaks clean | pass |

## Threat & Probe Matrix

| probe | expected | test |
| --- | --- | --- |
| app path `/Applications/a'; rm -rf ~ ;'.app` | single-quoted, reaches bash as `$1` verbatim | AS-quoting-roundtrip, PI-osascript-real-quoting |
| app path with `"` closing the AppleScript literal: `x" & (do shell script "id") & "` | escaped `\"`; decoded literal == input | AS-quoting-roundtrip |
| app path with `\` before `"` | `\\` then `\"` (order) | AS-quoting-roundtrip |
| newline in app path (AppleScript allows multi-line literals) | refused `ControlChar` | AS-control-refused |
| `install.sh` replaced by a symlink to `/tmp/evil` | `OutsideBundle`, nothing spawned | PI-symlink-out |
| `Resources/helper` dir symlinked out | `OutsideBundle` | PI-symlink-out |
| exe launched through a symlinked app path | canonicalize both sides → passes only for the real bundle's script | PI-symlink-out (variant: symlink to the whole app → passes, script inside the real app) |
| uid 0 (Agent run as root) | `AllowedUid::new(0)` → `None` → `Refused(BadUid)`, nothing spawned | AS-uid-bounds (the platform path with uid 0 needs root: core test only) |
| double click, tray + Settings together | one run | UM-second-click-ignored, CF-tray-and-settings-once |
| result of an old op arriving after a new one started | ignored (op mismatch) | HS-stale-done |
| check result arrives while an op runs | health updated, running kept, no item enabled | HS-check-while-running |
| Remove while a Tunnel is up | uninstall only (no `KillSwitchOff` from the Agent); Tunnel drops by bootout; the script releases the kill switch; reconnect policy sees `HelperDown` | CF-remove-runs-uninstall, `rev_remove_not_done_keeps_kill_switch` |
| stderr floods 10 MiB | read bounded at 64 KiB, the rest drained, outcome from last line | PI-stderr-bounded (stub osascript writes 1 MiB then `(4)`) |
| osascript killed by signal | `Failed(-1)` | HS-fail-maps |
| env injection (`DYLD_*`, `BASH_ENV`) into osascript / bash | `env_clear()`; PATH only | PI-env-cleared (stub records `env`) |


## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `make helper-install` / `make helper-uninstall` | writes the same root files | yes: same `helper-install.sh`, `SUDO_UID` path unchanged | SC-make-recipe-unchanged |
| Homebrew cask `uninstall` (034) | removes the Helper | out of scope; it will call `uninstall.sh` | Known limit 5 |
| `subscribe_loop` `HelperDown` / `State` | changes `Link` that the menu also gates on | yes: triggers a check | CF-start-check, CF-version-mismatch |
| Reconnect policy driver's own `Connect` | starts a Tunnel without the menu | no: not gated by helper health | Known limit 6 |
| global hotkey, launch connect (022/024) | connect through the menu item's enabled check | yes (view rule) | UM-connect-entries-gated, UM-hotkey-blocked |
| password prompt `PromptEffect::Connect` (012; `controller::prompt_connect` → `UiModel::begin_prompt_connect`) | starts a user Connect without the view's enabled check | yes (F1): `begin_prompt_connect` checks `connect_allowed()` | UM-connect-entries-gated, CF-prompt-submit-while-remove |
| trust flow `TrustEffect::Connect` (013; controller runs `on_click(MenuId::Profile)`) | Connect after a pin is stored | yes: through `on_click`'s view check | UM-connect-entries-gated, CF-trust-accept-while-missing |
| launch connect while health is `Checking` (022) | Connect at start before the first check answers | no: `Checking` adds no rule (D4) | Known limit 10 |
| SSO sign-in (020) | starts from a menu `Effect::Connect` | yes: through `on_click` | UM-connect-entries-gated (`on_click` row) |
| kill switch state file (032) | removed by uninstall | yes: existing `release_kill_switch` | SC uninstall row |
| `--ping-helper` CLI | uses `ping` | unchanged | — |

## Outbound order

The one external write is the osascript run. Before it: exe → bundle root → realpath → `CheckedScript::new` → regular-file check → osascript pin check → `AllowedUid::new` → `admin_argv`; any refusal returns `Refused(_)` with zero spawns (PI-symlink-out, PI-osascript-pinned, PI-not-bundled assert the stub's log is absent). Outcomes: `Done`, `Cancelled`, `Failed(code)`, `Refused(reason)` (HS-fail-maps, HS-cancel-maps). No job waits or deadlines: the admin prompt has no deadline (Known limit 3).

## Known limits

1. (task §8 KL1) The bundle is user-writable: a user-level process can change a bundled script, or swap a path component between the realpath check and osascript's open; approving the prompt runs it as root.
2. (task §8 KL2) Touch ID depends on macOS.
3. The admin prompt has no deadline; an install left at the prompt keeps the item `Installing…` until it is answered. Quit does not wait for it and does not kill osascript.
4. A Helper rebuilt with the same version string is `Ok` (no update offered); dev builds reinstall with `make helper-install`.
5. The cask's `uninstall` stanza is 034's.
6. The Reconnect policy driver's own reconnect attempts are not gated by helper health (a `Missing` Helper fails them anyway; an `Outdated` one with the same protocol serves them).
7. `do shell script` runs its command with `/bin/sh`; that command is `/bin/bash <script> [uid]`, so `helper-install.sh` and the wrappers keep to bash 3.2 syntax; the SC tests run them with `/bin/bash`.
8. (task §8 KL3, KL4) unchanged.
9. The cancel mapping reads osascript's `(-128)` error number from its stderr's last line (osascript's documented error format); a localized or changed format maps a cancel to `Failed(1)` (the user sees `Helper install failed (exit 1)`, nothing else changes).
10. While the first check has not answered (`Checking`), Connect follows only the existing link rules: a launch connect (022), a hotkey press or a click in that window reaches an `Outdated` Helper that still speaks the protocol (it serves the Tunnel, as in limit 6); a `Missing` Helper refuses it (link `Down`).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| task doc §2 bullet "Install" (`029-…md`:43) | `copies the Helper to` `/Library/PrivilegedHelperTools/<bundle id>/helper` `(root-owned)` | `copies the Helper to` `/Library/PrivilegedHelperTools/<bundle id>.helper` `(root-owned; D1)` |
| task doc §2 "Detection" (`029-…md`:35) | `"outdated" when its `Hello` version differs from the app's` | `"outdated" when its `Pong` version (after `Hello`) differs from the app's, or `Hello` is refused `UnsupportedVersion`; "not responding" for the other client errors (D2, D3)` |
| task doc §2 "Install" | `the script path and the allowed UID as the only arguments` | `/bin/bash, the script path and (install) the allowed UID as the shell command's only words` |
| task doc AC 4 | `A Helper whose `Hello` version differs` | `A Helper whose `Ping` version differs (or whose `Hello` is refused for its protocol version)` |
| task doc §8 Known limits | (none) | add plan Known limits 3, 4, 6, 7, 9 (applied by the orchestrator in 49bd9fd as items 5–9) |
| task doc §8 Known limits, after item 9 (plan fix F1) | (none) | `  10. While the app's first Helper check has not answered, Connect follows only the existing link rules: a launch connect, a hotkey press or a click in that window reaches an outdated Helper that still speaks the protocol (it serves the Tunnel, as in item 7); a missing Helper refuses it.` |
| `crates/core/src/ui_model/mod.rs` module docs, `begin_prompt_connect` doc (`Some(id)` when a menu `Connect` of `p` would be allowed now (link up with …)) | `(link up with Idle, Exited or Suspended (task 014), no click in flight, no Quit wait, the Reconnect policy not attempting, p known)` | `(link up with Idle, Exited or Suspended (task 014), no click in flight, no Quit wait, the Reconnect policy not attempting, p known, and the Helper neither missing nor outdated nor being installed, updated or removed (task 029))` |
| `crates/core/src/ui_model/mod.rs` module docs "Profile items: all disabled while …" | `Profile items: all disabled while Starting, Down, a click is pending, a Quit waits, or the password prompt is open (task 012), or the trust flow is open (task 013, …);` | add `or, for an item that would connect, the Helper is missing or outdated or an install, update or removal runs (task 029, UiModel::connect_allowed);` |
| `docs/01-technical-specs/07-coding-standards/app.md`:103 | `The helper is a LaunchDaemon installed through `SMAppService` (or an installer that asks for admin rights in development builds)` | `The helper is a LaunchDaemon the app installs, updates and removes through the macOS administrator prompt (`/usr/bin/osascript -e 'do shell script … with administrator privileges'` running the bundled `Contents/Resources/helper/install.sh` / `uninstall.sh`, task 029, ADR 0013); `make helper-install` runs the same script with sudo` |
| `app.md` _Security_ "The Agent runs one:" | `The Agent runs one: the pinned openconnect copy …` | `The Agent runs two: /usr/bin/osascript (task 029: pin-checked, fixed 3-element argv from ocui_core::helper_setup::admin_argv, cleared environment with PATH only) and the pinned openconnect copy …` |
| `app.md` _Layout_ `packaging/` list | `… helper-install.sh, vpnc-wrapper.sh, …` | add `app-helper-install.sh, app-helper-uninstall.sh` |
| `app.md` _Layout_ `crates/core/` line | `… state machines (incl. the menu, Settings, …)` | add `the Helper install model (helper_setup)` |
| `app.md` _Packaging and release_ | (none) | `make bundle` copies `install.sh`, `uninstall.sh` and `helper-install.sh` into `Contents/Resources/helper/` (0755); `check-bundle.sh` checks them |
| `docs/01-technical-specs/01-architecture/architecture.md`:5 | `launchd/SMAppService` | `launchd (the Helper installed through the administrator prompt, task 029)` |
| `docs/01-technical-specs/05-security/threat-model.md`:80 | `Development builds use an admin-prompt installer instead of `SMAppService` and skip the code signature peer check (UID check only). Release builds must not.` | `Every build installs the Helper through the administrator prompt running the bundled script (task 029, ADR 0013); with no team id the Helper checks the peer UID only. A user-level process that can write the app can change the script before the user approves (task 029 Known limit 1).` |
| `docs/01-technical-specs/01-architecture/decisions/0001-agent-helper-split.md`:19 | `SMAppService, signed bundle` | leave (ADR history); ADR 0013 supersedes — no edit |
| `README.md` _Install the Helper_ | development-only text | add _First launch_: `Install Helper…`, the admin prompt, `Update Helper…`, Settings → Helper → `Remove…`; manual removal: `sudo launchctl bootout system/<id>.helper; sudo rm -f /Library/LaunchDaemons/<id>.helper.plist /Library/PrivilegedHelperTools/<id>.helper; sudo rm -rf /Library/PrivilegedHelperTools/<id>`; plus: `Install Helper…` copies the Helper and openconnect out of the app, so it works from a DMG-mounted or translocated app too` |
| `packaging/helper-install.sh` header | usage lines, exit 2 list | add `--allowed-uid`, `valid_src_path` rule |
| `packaging/bundle.sh` header | file list | add `Contents/Resources/helper/` |
| `crates/agent/src/platform/mod.rs`:1–3 docs | module list | add `helper_install` (forbids unsafe) |
| `crates/agent/src/runtime/helper_client.rs` `TokioSleeper` doc | `ended early (false) when shutdown…` | add `or (true) when nudge changes` |

## Step-by-Step Instructions

1. Core `helper_setup/` (mod, applescript, osascript, tests): AS-*, HS-* first (red), then code.
2. `ui_model`: `MenuId` variants (+ parse/Display round-trip test rows), `Effect` variants, `UiModel.helper`, `connect_allowed()` used by the view rule and `begin_prompt_connect`; UM-* tests (UM-connect-entries-gated first).
3. Script: `helper-install.sh` `--allowed-uid`, `valid_src_path`; wrappers; SC-* tests in `crates/helper/tests/install_script.rs` (run with `/bin/bash`).
4. `bundle.sh` / `check-bundle.sh`; BC-scripts-bundled in `crates/agent/tests/bundle_check.rs`.
5. Agent `platform/helper_install.rs` + `platform/mod.rs` export (`#[forbid(unsafe_code)]`; update `tests/build_config.rs` if it lists platform modules); PI-* tests.
6. `runtime/helper_check.rs`, `TokioSleeper.nudge`, `UiMsg` variants.
7. Controller: deps field (`None` in the 10 existing flow tests' `ControllerDeps`), effects, triggers; `tray::run` passes `Some(MacHelperInstaller)`; new `tests/helper_setup_flow.rs` (CF-*) with `support/installer_fake.rs` (gated, recording).
8. Settings row: `settings_view::helper_row`, `tray::draw_settings`; SV-*.
9. Docs: Doc fixes rows (except task doc, which the orchestrator applies).
10. Quick runs, one `make x` call: `CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo nextest run -p ocui-core -E 'test(helper_setup) | test(ui_model::)' && cargo nextest run -p agent -E 'binary(helper_setup_flow) | binary(bundle_check) | binary(password_prompt_flow) | binary(trust_flow) | binary(menu_flow) | test(platform::helper_install) | test(settings_view)' && cargo nextest run -p helper -E 'binary(install_script)'"`; then `make security`, `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G5 each have invariant, threat line, allow-list, default branch and refusal (`Refusal::OutsideBundle`, `None`, exit 2, `Refused(OsascriptUnpinned)`); §8b shapes → AS-outside-bundle, PI-symlink-out, AS-quoting-roundtrip, AS-control-refused, AS-uid-bounds, AS-default-refuses |
| 2 Kinds | pass | closed lists: `HelperHealth` (5), `HelperOp` (3), `ScriptKind` (2), `InstallOutcome` (4), `Refusal` (9 incl. `BadUid`), `CheckError` (3, last arm `Other` → `NotResponding`), `MenuId` +2; unlisted `ClientError` kinds → `Other` by exhaustive match; searched `rg 'enum ClientError' crates/agent` (6 kinds, mapped in D3) |
| 3 Locks | N/A — no lock; one op at a time is a UI-thread state field (G3) |  |
| 4 Tests | pass | every AC 1–7, §8 (3 cases + KLs), §8b (5 shapes), §9b (002, 009/011, 032, 023), §13 (11 lines) has a row; F1's three new paths have UM-connect-entries-gated, CF-prompt-submit-while-remove, CF-trust-accept-while-missing; human QA §11 lines are covered by SC/CF rows plus the developer's manual run (Not run at quick) |
| 5 Known limits | pass | 10 entries; 3, 4, 6, 7, 9 are task §8 items 5–9 (49bd9fd); 10 (launch connect during `Checking`) has a Doc fixes row with the exact §8 item 10 text |
| 6 Siblings | pass (redone after F1) | searched `rg -n 'helper-install.sh' -g '!target'` (Makefile, install_script.rs, README, app.md, it.sh docs); `rg -n 'HelperDown' crates/agent/src` (subscribe loop, controller); `grep -n 'Effect::Connect(' crates/core/src/ui_model/mod.rs` → one emitter (`on_click`, :1069, behind the view check; `on_hotkey` and `on_launch_connect` call `on_click`); `grep -rn 'PromptEffect::Connect\|TrustEffect::Connect' crates` → `controller::prompt_connect` (→ `begin_prompt_connect`, not view-checked: now gated) and `TrustEffect::Connect` (→ `on_click`); `grep -n 'self.connect(\|connect_task\|spawn_sign_in(' crates/agent/src/ui/controller.rs` → callers are `Effect::Connect` and `prompt_connect` only; the Reconnect driver's `attempt_task` is KL 6; launch connect during `Checking` is KL 10. Each hit is a Siblings row |
| 7 Doc fixes | pass | searched `rg -n SMAppService docs crates README.md` (app.md:103, architecture.md:5, threat-model.md:80, ADR 0001:19, requirements.md:178 open-question row — historical, resolved, left), `rg -n 'The Agent runs one' docs` (app.md Security), `rg -n "Hello. version" docs/03-backlog/tasks/p03-hardening-release/029*` (§2, AC 4); after F1: `rg -n 'would be allowed now' crates/core/src/ui_model` (`begin_prompt_connect` doc) and `rg -n 'Profile items: all disabled while' crates/core/src/ui_model` (module docs) → two rows; §4c and AC 6 text applied by the orchestrator (F2, 49bd9fd); each is a row |
| 8 Outbound order | pass | all checks before the spawn; refusal → zero spawns (3 PI rows); 4 outcomes each with a row |
| 9 Stale text | pass | no open decision left (D1–D13 have a _Built_ choice for plan review), round 1, Rust/bash idioms only |

## Plan fix

Plan review `029-log-rev-r1-plan.md` (FAIL; normal: F1; F2 wording applied by the orchestrator in 49bd9fd).

| finding | what changed |
| --- | --- |
| F1 — Connect paths outside the menu's enabled check | One predicate `UiModel::connect_allowed()` (existing rules + `!helper.blocks_connect()`) now backs both the Profile-item enabled rule and `begin_prompt_connect`, the only model path that starts a user Connect without the view check (D4, Architecture `ui_model`). The trust flow's `TrustEffect::Connect` already runs as `on_click` (view-checked): listed, tested. Launch connect / hotkey / click while `Checking`: Known limit 10, with the exact task §8 item 10 text in _Doc fixes_. New Test rows: UM-connect-entries-gated (class table: 5 entries × 6 blocking states, plus control rows), CF-prompt-submit-while-remove, CF-trust-accept-while-missing. New Siblings rows: password prompt, trust flow, launch during `Checking`, SSO. New Doc fixes rows: task §8 item 10, two `ui_model` docstrings |
| Non-blocking notes | taken: one length limit (900 bytes) on both sides; PI-osascript-real-quoting runs with the cleared env; step 10's command rewritten as separate `cargo nextest run` calls; README sentence on a DMG-mounted / translocated app goes with the README Doc fixes row at build |

Self-review redone in full (rows 4–7 updated above; rows 1–3, 8, 9 re-checked: unchanged).

## Build notes (round 1)

| item | what changed vs the plan | rows / doc fixes |
| --- | --- | --- |
| `MacHelperInstaller::locate` | names the app from `NSBundle.mainBundle.bundlePath` (must end `.app`, else `NotBundled`), not `std::env::current_exe()` (`make security`'s semgrep rule `current-exe` blocks it); the realpath checks are unchanged | PI-not-bundled (bundle paths), `the_test_binary_is_not_bundled` |
| Known limit 11 (new) | the main bundle is the app the Agent was started from: a process running as the user that starts an Agent from another app gets that app's script offered to the administrator prompt; same trust as Known limit 1 | Doc fixes row below; written in `platform/helper_install.rs` module docs |
| `RecordingInstaller` | `tests/support/installer_fake.rs`; `password_prompt_flow` and `trust_flow` got `harness_with` / `harness_setup` (existing harnesses pass `None`) | CF-prompt-submit-while-remove, CF-trust-accept-while-missing |
| fake Helper | answers `Ping` (`set_version`) and can refuse `Hello` (`refuse_hello`) | CF-version-mismatch |

### Doc fixes (round 1; the orchestrator applies the task-doc row)

| file:line | old | new |
| --- | --- | --- |
| task doc §8 Known limits, after item 10 | (none) | `  11. The app is the main bundle the running Agent was started from: a process running as the user that starts an Agent from another app gets that app's install script offered to the administrator prompt (the same trust as item 1).` |

## Fix Round 2

| finding | rule it breaks | siblings checked | change | test |
| --- | --- | --- | --- | --- |
| sec F1 — Remove sent `KillSwitchOff` before the administrator prompt was answered | a side effect committed before the authorization it depends on (AC 6: cancel changes nothing) | `install_task` (the only op runner: now `run_op` only, no Helper I/O); `run_op` (`locate` → `uid` → `admin_argv` → `run`: no write before `run`); the controller on a request (`UiModel::on_helper_request`: UI state only, the running flag and the cleared failure note; nothing sent); Install/Update (no Helper message before the prompt); `check_task` (read-only `Hello` + `Ping`, after `Done`/`Failed` only) | dropped the pre-send and `install_task`'s `helper` parameter; `helper_check.rs` and controller module docs; README Remove text and manual removal (`pfctl -a com.apple/250.<id> -F rules`, `rm` of `/Library/Application Support/<id>/killswitch.toml`, as `helper-install.sh` `release_kill_switch` uses) | `rev_remove_not_done_keeps_kill_switch` (6 outcomes), `remove_runs_uninstall_without_kill_switch_off` |

