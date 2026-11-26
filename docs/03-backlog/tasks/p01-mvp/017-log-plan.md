# 017 — development plan

run: quick · round 1 · mode: build · plan review: yes

## Decisions for the plan reviewer

| # | Decision | Why | Alternative rejected |
| --- | --- | --- | --- |
| D1 | `make perf` quits the Agent with a new hidden flag `agent --perf-quit-after-secs <1..=3600>`: the event loop sends `UserEvent::Menu(MenuId::Quit)` (the path a click on Quit takes, as `--self-test-quit` does) once that many seconds have passed since start. The script passes `settle + window + 5`. | §2 says "quit the Agent through Quit"; nothing outside the process can click the menu, and the Agent has no local IPC of its own. A single `WaitUntil` deadline costs no CPU at idle. | `osascript … to quit` (goes through `NSApplication terminate:`, which winit ends with `exit()`: not the Quit path, `run_app` never returns); SIGTERM (no handler; kills, not Quit). |
| D2 | Exit codes 0 / 1 / 2 are those of `scripts/app-perf.sh`. `make perf` itself exits 2 on any recipe failure (make's own rule: `make: *** [perf] Error 1` for a budget miss, `Error 2` for a setup error). Tests assert the script's codes, and `make perf`'s exit 2 + message for the no-GUI case. | GNU make and make 3.81 always exit 2 when a recipe fails; no recipe can change that. | — (no make-level way exists). Needs the AC/§2 wording fix in _Doc fixes_ row DF1. |
| D3 | Test knobs `PERF_SETTLE_SECS` / `PERF_WINDOW_SECS` (whole numbers 1..=600, default 30 / 60) let tests run the script in a few seconds; `make perf` never sets them. | A 90 s run per test case is too slow for `make test`. | Faking `sleep` (the quit timing then can't be honoured by a real child). |
| D4 | The automated "exit 0 on current code" check runs the script against stubs (fake `ps`); the real release bundle is measured once by `make perf` during the build (row in _Commands run_) and by QA. | The test binary is a debug build (larger RSS, slower settle): its RSS says nothing about the release budget and would flake. | Running the debug Agent through the budget in `make test`. |
| D5 | The x86_64 step is `scripts/check-x86.sh`, called from `make typecheck` (so `check` gets it, target count unchanged except `perf`); it takes an optional `--manifest-path <file>` so a test can point it at a planted crate. | The AC needs a test that the step fails on arm64-only code without cross-checking the whole workspace from a copy. | Inline `cargo check --target …` in the Makefile (untestable on a planted crate). |

## Architecture & Design

### Files and items

| Where | Item | What it is |
| --- | --- | --- |
| `rust-toolchain.toml` | `targets = ["aarch64-apple-darwin", "x86_64-apple-darwin"]` | rustup installs both std libs with the toolchain (`make host-tools` → `rustup toolchain install`) |
| `.cargo/config.toml` (new) | `[env] MACOSX_DEPLOYMENT_TARGET = { value = "13.0", force = true }` | every rustc, linker and build-script (cc) run of the workspace targets macOS 13.0, for both triples; `force` so a value in the caller's environment can't override it |
| `Makefile` | `typecheck` gains `bash scripts/check-x86.sh`; `bundle` no longer depends on `build`: it runs `cargo build --release --locked --workspace --target aarch64-apple-darwin --target x86_64-apple-darwin` then `bash packaging/bundle.sh`; new `perf` target; `.PHONY` + help texts | `build` (host, `target/release/`) and `helper-install` unchanged |
| `scripts/check-x86.sh` (new) | `cargo check --workspace --all-targets --all-features --locked --target x86_64-apple-darwin [--manifest-path <file>]` | args: none or exactly `--manifest-path <file>`; anything else → usage, exit 2; target not installed (`rustup target list --installed` has no line `x86_64-apple-darwin`) → message naming `make host-tools`, exit 2; otherwise cargo's exit status |
| `packaging/bundle.sh` | reads `target/{aarch64,x86_64}-apple-darwin/release/{agent,helper}`; `lipo -create -output Contents/MacOS/<bin> <x86_64> <arm64>` per binary; Info.plist unchanged (`LSMinimumSystemVersion` 13.0 is already written) | a missing slice → `bundle: <path> is missing: run make bundle` exit 1 |
| `packaging/check-bundle.sh` | new items: `LSMinimumSystemVersion` is the string `13.0`; for each regular file under the bundle that `lipo -archs` reads (a Mach-O): its arch set is exactly {`x86_64`, `arm64`}, and for each slice `vtool -arch <a> -show-build` lists exactly one `LC_BUILD_VERSION`, platform `MACOS`, `minos 13.0`, and no `LC_VERSION_MIN_*` | each failure named: `<file>: archs are '<list>', not x86_64 arm64`; `<file> (<arch>): minos is '<v>', not 13.0`; `<file> (<arch>): no LC_BUILD_VERSION`; `LSMinimumSystemVersion is not 13.0`. Contents/MacOS/agent and helper are always checked (they are required executables); a file `lipo` can't read is not a Mach-O and is skipped |
| `scripts/app-perf.sh` (new) | `--session-check` → session check only; `<agent binary> [agent args…]` → full run (below) | closed arg forms; none → usage exit 2 |
| `crates/agent/src/cli.rs` | `#[arg(long, hide = true, conflicts_with_all = ["ping_helper", "self_test_quit"], value_parser = value_parser!(u64).range(1..=3600))] pub perf_quit_after_secs: Option<u64>`; `Cli::quit_after() -> Option<Duration>` | out-of-range / with `--ping-helper` → clap exit 2 |
| `crates/agent/src/ui/tray.rs` | `TrayOptions.quit_after: Option<Duration>`; `TrayApp.quit_at: Option<Instant>` (= start + d); `about_to_wait`: `if quit_at <= now` → `quit_at = None` and `proxy.send_event(UserEvent::Menu(MenuId::Quit.to_string()))`; `quit_at` joins the `next` deadline min | pure helper `fn quit_due(quit_at: Option<Instant>, now: Instant) -> bool` (unit-tested) |
| `crates/agent/src/main.rs` | passes `cli.quit_after()`; `#[cfg(feature = "perf-selftest")] agent::perf_selftest::start_if_requested();` just before `tray::run` (menu-bar path only) | |
| `crates/agent/Cargo.toml` | `[features] perf-selftest = []` (not in `default`); dev-deps `serde_json`, `toml` (workspace, already in `Cargo.lock`) | |
| `crates/agent/src/perf_selftest.rs` (new, `#[cfg(feature = "perf-selftest")] #[forbid(unsafe_code)] pub mod`) | `pub const BUSY_VAR = "OCUI_PERF_SELFTEST_BUSY"`; `pub fn busy_requested(raw: Option<&OsStr>) -> bool` (closed list: exactly `1` → true; unset and every other value → false); `pub fn start_if_requested()` spawns one thread `perf-selftest-busy` looping `std::hint::spin_loop()` when `busy_requested(var_os(BUSY_VAR))` | compiled only with the feature; `make build` / `make bundle` pass no feature |
| `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, tech spec §8 | _Doc fixes_ | |

### `scripts/app-perf.sh` run order

1. Args: none → usage exit 2. `--session-check` must be alone.
2. Knobs: `PERF_SETTLE_SECS`, `PERF_WINDOW_SECS` unset → 30 / 60; set → `^[0-9]+$` and 1..=600, else `perf: PERF_…=<v> is not a whole number 1..600` exit 2.
3. Session: `launchctl managername` stdout (with `LC_ALL=C`) must be exactly `Aqua`; any other output, empty output or a non-zero exit → `perf: needs a logged-in GUI session (launchctl managername: '<x>')` exit 2. `--session-check` stops here with 0.
4. Agent path: not an executable regular file → exit 2.
5. Launch `"$agent" "$@" --perf-quit-after-secs $((settle + window + 5))` in the background (stdout to /dev/null, stderr inherited); `trap` on EXIT/INT/TERM kills it if still running.
6. `sleep settle` (no sample is taken during it: spikes there are not seen by construction).
7. `window` times: agent not alive → `perf: the agent exited during the measurement` exit 2; `LC_ALL=C ps -o rss=,%cpu= -p <pid>` → exactly two fields, RSS `^[0-9]{1,9}$` (KiB), CPU `^[0-9]{1,4}(\.[0-9]{1,2})?$` scaled to hundredths (integers only); anything else → `perf: cannot read ps output '<line>'` exit 2; `sleep 1`.
8. Report (stdout):
   - `perf: idle Agent, <window> samples after a <settle> s settle`
   - `perf: RSS peak <p> MB, mean <m> MB (budget: peak < 30 MB)` (MB = KiB / 1024, one decimal)
   - `perf: CPU mean <a> %, max <x> % (budget: mean <= 0.5 %)` (two decimals)
   - `perf: PASS` or `perf: FAIL (<RSS|CPU|RSS and CPU> over budget)`
   Budget: pass iff `peak_kib < 30720` and `sum_hundredths <= 50 * window` (integer arithmetic).
9. Wait for the agent to quit until `launch + quit_after + 10 s`; still running → SIGTERM, `perf: the agent did not quit through Quit` exit 2; its exit status ≠ 0 → `perf: the agent exited with status <n>` exit 2.
10. Exit 0 (PASS) or 1 (FAIL).

### `make perf`

```make
perf: ## Idle budget of the bundled Agent (no Tunnel, no window): 30 s settle, 60 s of ps samples; peak RSS < 30 MB and mean CPU <= 0.5 %; human-run, needs a GUI session (not part of check)
	@bash scripts/app-perf.sh --session-check
	@$(MAKE) -s bundle
	@bash scripts/app-perf.sh "target/release/bundle/OpenConnect UI.app/Contents/MacOS/agent"
```

### Core vs platform, threads, IPC

- Core: no change. The quit deadline is a pure function in `ui/tray.rs`; the env parse is a pure function in `perf_selftest.rs`.
- Threads: the quit deadline runs on the main thread inside `about_to_wait` (no new thread). The busy thread exists only with the feature **and** `OCUI_PERF_SELFTEST_BUSY=1`.
- IPC: none new. The perf run uses the production socket (release builds refuse `--socket` for the menu-bar app); with no Helper the menu shows `Helper not running`, which is part of idle.

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list (passes) | Default branch |
| --- | --- | --- | --- | --- | --- |
| G1 check-bundle arch set | `lipo -archs` (Mach-O header parse) | every Mach-O in the bundle runs on both Mac architectures | catches a single-arch or wrong-arch build reaching a bundle; doesn't check that the code runs on Intel (Known limit 1) | arch set == {`x86_64`, `arm64`} | any other set (incl. `arm64e`, 3 slices) → fail; test plants `x86_64 arm64 arm64e` (built in the test) |
| G2 check-bundle minos | `vtool -arch <a> -show-build` (load-command dump), key/value lines per `Load command` block | every slice declares macOS 13.0 as its minimum | catches a raised deployment target (a new crate's build script, an env override); not runtime API use above 13.0 | exactly one `LC_BUILD_VERSION`, `platform MACOS`, `minos 13.0`, no `LC_VERSION_MIN_*` | any other minos (12.0, 14.0, 13.0.1), missing block, other platform → fail |
| G3 LSMinimumSystemVersion | `plutil -extract` + `plutil -type` | Info.plist says 13.0 | wrong or missing key | type `string`, value `13.0` | absent, integer, other value → fail |
| G4 GUI session | `launchctl managername` | `make perf` measures only in a logged-in GUI session | SSH / background session runs; not a GUI session with no menu bar visible | stdout exactly `Aqua` | anything else (`Background`, `aqua`, `Aqua ` with a trailing space, empty, launchctl failure, a value defined in the test) → exit 2 |
| G5 perf knobs | bash `^[0-9]+$` + range | the timings are whole seconds 1..600 | typo'd values | `1`..`600` | `0`, `601`, `abc`, empty, `-1`, `1.5` → exit 2 |
| G6 ps sample | field count + regex over `ps`'s machine output | only numbers reach the budget arithmetic | locale decimals, a vanished pid | two fields, RSS digits, CPU digits with ≤ 2 decimals | anything else → exit 2 |
| G7 busy env | `busy_requested` exact compare | the busy loop starts only on `1` | accidental activation | `Some("1")` | unset, `""`, `0`, `true`, `1 `, `11`, a non-UTF-8 value → false |
| G8 busy loop compiled out of the product | by construction: `perf-selftest` not in `default`, no member enables it, `bundle`'s cargo line passes no feature flag | the shipped Agent has no busy hook | a release built with the feature | — | test parses `cargo metadata` and `make -n bundle` |
| G9 `--perf-quit-after-secs` | clap `value_parser!(u64).range(1..=3600)`, `conflicts_with_all` | the flag only schedules the existing Quit | out-of-range values | 1..=3600, menu-bar mode only | 0, 3601, `x`, with `--ping-helper` / `--self-test-quit` → exit 2 |
| G10 check-x86 args | closed `case` | the step checks the workspace (or one test manifest) | — | no args; `--manifest-path <file>` | any other arg, `--manifest-path` without a value → exit 2 |

## Test Table

Test files: `crates/agent/tests/bundle_check.rs` (BC), `crates/agent/tests/perf_check.rs` (PC, new), `crates/agent/tests/build_config.rs` (CF, new), unit tests in `cli.rs`, `ui/tray.rs`, `perf_selftest.rs`. Tests that run `make` remove `MAKEFLAGS`, `MFLAGS`, `MAKELEVEL` from the child env (000.01.01). Fake tools are shell scripts in a temp dir put first on `PATH`.

| source | test | status |
| --- | --- | --- |
| AC1 / §13.1 positive | BC `check_bundle_accepts_a_complete_bundle`: fixture agent/helper compiled in the test with `cc -arch arm64 -arch x86_64 -mmacosx-version-min=13.0`; plus a non-Mach-O extra file in Resources. Green: exit 0, stdout `check-bundle: ok\n`. Red (before the change): n/a (positive); the updated fixture would fail red on the old `/usr/bin/true` fixture for the new items | planned |
| AC1 / §13.1 negative (single-arch) | BC `check_bundle_refuses_each_missing_item` new rows: helper `lipo -thin arm64`; agent thin `x86_64`. Expected exit 1, stderr `archs are 'arm64', not x86_64 arm64` / `'x86_64'` | planned |
| AC1 / §13.1 negative (minos 14.0) | rows: both slices `-mmacosx-version-min=14.0` → `minos is '14.0', not 13.0`; mixed (x86_64 13.0 + arm64 14.0) → names `(arm64)`; 12.0 → `minos is '12.0'` | planned |
| G1 default branch | rows: `x86_64 arm64 arm64e` (3 slices built in the test) → `archs are`; `/usr/bin/true` copy (`x86_64 arm64e`) → `archs are` | planned |
| G2 default branch | row: x86_64 slice built with `-mmacosx-version-min=10.13` (gets `LC_VERSION_MIN_MACOSX`, no `LC_BUILD_VERSION`) + arm64 13.0 → `(x86_64): no LC_BUILD_VERSION` | planned |
| AC1 "every Mach-O" | row: an extra universal Mach-O with minos 14.0 in `Contents/Resources/` (signed) → `minos is '14.0'` naming that file | planned |
| AC2 / G3 | rows: `LSMinimumSystemVersion` absent, `14.0`, integer 13 → `LSMinimumSystemVersion is not 13.0`; positive fixture has it | planned |
| §9b existing checks | the existing 12 refusal rows keep passing with the new fixture | planned |
| AC1 real bundle | `make bundle` (Commands run): exit 0, ends `check-bundle: ok`; `lipo -archs` of both binaries printed `x86_64 arm64` | planned |
| AC3 / §13.2 | PC `x86_step_fails_on_arm64_only_code`: temp crate (own `[workspace]`, lockfile via `cargo generate-lockfile`) with `#[cfg(target_arch = "aarch64")] fn only_arm() {}` called from `main` unconditionally. Red: `bash scripts/check-x86.sh --manifest-path <tmp>/Cargo.toml` exit ≠ 0, stderr has `cannot find function` `only_arm`. Control: host `cargo check` of the same crate exit 0 (asserted only when `cfg!(target_arch = "aarch64")`); the crate without the planted call → script exit 0 | planned |
| AC3 wiring | PC `typecheck_runs_the_x86_step`: `make -n typecheck` output has a line whose whitespace tokens equal `bash scripts/check-x86.sh` | planned |
| G10 | PC `check_x86_refuses_unknown_args`: `--foo`, `--manifest-path` alone, two manifests → exit 2, `usage:` | planned |
| §8 x86 target missing | `check-x86.sh` message path: N/A for an automated test — removing the target from the host toolchain is destructive; Known limit 4; message read in review | N/A — needs uninstalling a rustup target |
| AC3 workspace | `bash scripts/check-x86.sh` on the workspace (Commands run): exit 0 | planned |
| AC4 / §13.3 busy | PC `perf_fails_on_the_busy_agent` (`#[cfg(feature = "perf-selftest")]`): `scripts/app-perf.sh $CARGO_BIN_EXE_agent --socket <tmp>/none.sock`, `HOME` temp, `OCUI_PERF_SELFTEST_BUSY=1`, `PERF_SETTLE_SECS=2`, `PERF_WINDOW_SECS=3`, fake `launchctl` = `Aqua`. Green: exit 1, stdout has `perf: FAIL (CPU over budget)` | planned |
| AC4 / §13.3 pass (logic) | PC `perf_passes_and_prints_the_report`: stub agent (honours `--perf-quit-after-secs` by sleeping that long, exit 0), fake `ps` → `20480 0.1`. Green: exit 0, stdout exactly the 4 report lines (`RSS peak 20.0 MB, mean 20.0 MB`, `CPU mean 0.10 %, max 0.10 %`, `perf: PASS`) | planned |
| AC4 pass (real) | `make perf` on the release bundle (Commands run): exit 0, report lines; if it misses the budget the result is recorded and a Bug is proposed (NFR-PERF-001 check part, §8 Known limit 3) | planned |
| AC4 boundaries | PC `perf_budget_boundaries` (table): RSS 30719 → 0; 30720 → 1 `RSS over budget`; CPU 0.5 constant → 0; 0.51 → 1 `CPU over budget`; samples `0.0, 1.5, 0.0` (fake ps reads a counter file) → mean 0.50 → 0 with `max 1.50 %` (mean, not max); RSS 30720 + CPU 0.6 → `RSS and CPU over budget` | planned |
| §8 settle spikes | PC `perf_samples_only_the_window`: fake ps appends one line per call to a file; after the run the file has exactly `PERF_WINDOW_SECS` lines and each recorded argv is `-o rss=,%cpu= -p <pid>` with `LC_ALL=C` | planned |
| G6 | PC `perf_refuses_unreadable_samples` (table): `abc 0.1`, empty, `1 2 3`, `20000 0,5`, `20000 0.123` → exit 2 `cannot read ps output` | planned |
| G5 | PC `perf_refuses_bad_knobs` (table): `0`, `601`, `abc`, empty, `-1`, `1.5` → exit 2 naming the variable; `1` and `600` accepted (shown by the run going on to the next check: agent path `/nonexistent` → `is not an executable`) | planned |
| AC5 / §13.4 script | PC `perf_needs_a_gui_session` (table): fake launchctl prints `Background`, `aqua`, `Aqua ` , empty, `TestOnlySession` (defined in the test), exits 1 → exit 2, stderr has `needs a logged-in GUI session`; `Aqua` → `--session-check` exit 0 | planned |
| AC5 / §13.4 make | PC `make_perf_over_ssh_exits_2_without_building`: `make -s perf` with fake `launchctl` (`Background`) and fake `cargo` (writes a marker) first on `PATH`, `HOME` temp. Green: exit 2, stderr has `needs a logged-in GUI session`, no marker | planned |
| setup errors | PC `perf_setup_errors` (table): stub exits at once → `exited during the measurement`; stub ignores the flag (sleeps 3600) → `did not quit through Quit` and the stub's pid is gone after; stub quits with 3 → `exited with status 3`; no args → `usage:`; agent path a directory → `is not an executable`. All exit 2 | planned |
| AC6 / §13.5 | PC `make_help_lists_perf_and_check_does_not_run_it`: `make help` → first token of each line includes `perf`; `make -n check` → the line with `heavy-lock.sh run --app app check --`: tokens after `--output-sync=target` == `[fmt-check, lint, typecheck, test, security]` | planned |
| G8 | CF `perf_selftest_is_off_in_the_product`: `cargo metadata --no-deps` (serde_json) → agent `features.default` lacks `perf-selftest`; no workspace member depends on `agent`; `make -n bundle` cargo line tokens contain `--target aarch64-apple-darwin`, `--target x86_64-apple-darwin` and none starting `--features`/`--all-features` | planned |
| config | CF `toolchain_lists_both_mac_targets` (toml parse of `rust-toolchain.toml`) and `cargo_config_pins_macos_13` (`[env].MACOSX_DEPLOYMENT_TARGET == {value: "13.0", force: true}`) | planned |
| G7 | unit `perf_selftest::tests::busy_only_on_exactly_1` (table incl. a non-UTF-8 `OsStr` and `TestOnlyValue`) | planned |
| G9 | unit `cli::tests::perf_quit_after_values`: 1, 3600 → `Some`; 0, 3601, `x` → clap error kind `ValueValidation`/`InvalidValue`; with `--ping-helper` / `--self-test-quit` → `ArgumentConflict`; absent → `None` | planned |
| D1 deadline | unit `tray::tests::quit_due_only_at_or_after_the_deadline`: `None` → false; `now - 1 ms` → false; `now` → true; `now + 1 ms` deadline → false | planned |
| D1 end to end | PC `agent_quits_after_perf_quit_after_secs`: `$CARGO_BIN_EXE_agent --perf-quit-after-secs 1 --socket <tmp>`, `HOME` temp → exits 0 within 30 s, stdout empty | planned |
| §9b helper-install | unchanged (`cargo build --release -p helper`, `target/release/helper`, host slice) | N/A — no change to that target or its path |
| §9b sign/notarize | unchanged paths; `codesign` signs a universal binary as one | N/A — no change; existing `sign_and_notarize_name_what_they_need` still runs |
| §9b heavy-run lock | `perf` is not added to the lock's closed list (`check`, `test`, `test-related`) | N/A — unchanged list; the AC6 test shows `check` doesn't run `perf` |
| §8b | not security_sensitive / data_loss | N/A — task doc §8b |
| §13 Core / UI thread / OS states / IPC | task doc line | N/A — build and measurement only (the quit deadline adds no state to the model) |
| QA Intel / macOS 13 | §11 human steps | N/A — Known limit 1 (no Intel Mac / macOS 13 here) |

## Threat & Probe Matrix

| Probe | Expected | Test |
| --- | --- | --- |
| `MACOSX_DEPLOYMENT_TARGET=14.0 make bundle` | `force = true` keeps 13.0; check-bundle passes | Commands run (one manual run), CF config test |
| a planted x86_64-only cfg item (mirror of AC3) | host check fails, already covered by `typecheck` | n/a (host step) |
| ps from a vanished pid (agent crashed mid-window) | exit 2 `exited during the measurement` | PC setup errors |
| two `make perf` runs at once | each measures its own child pid; two menu-bar items appear (Known limit 5) | — |
| Ctrl-C during `make perf` | trap kills the agent | probe by hand during build |
| a Tunnel up through the installed Helper while measuring | Quit asks about the Tunnel → no immediate quit → `did not quit` exit 2 (Known limit 5) | PC setup errors (stub) |
| perf-selftest compiled into `make bundle` | impossible by construction | CF G8 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `make build` (host release build, `target/release/`) | builds binaries | unchanged; not used by `bundle` any more | README row updated (DF) |
| `make helper-install` (copies `target/release/helper`) | ships a Helper binary | unchanged (host slice, §9b) | N/A row |
| `packaging/sign.sh`, `notarize.sh` (same bundle path) | change the bundle | path unchanged; universal binaries sign as one | existing test |
| other Quit triggers: menu click, `--self-test-quit` | send `Menu(Quit)` | the new flag sends the same event | D1 end-to-end row |
| `make dev` / `bacon` | builds the agent | host only, unaffected | — |

## Outbound order

N/A — no outbound call or job.

## Known limits

1. Intel is only compiled (`check-x86.sh`) and linked (`make bundle`), not run, on this Apple Silicon setup; Intel and macOS 13 behaviour are QA steps (task §8 Known limit 1).
2. `make perf` measures one idle scenario: no Tunnel, no window, the production socket (task §8 Known limit 2).
3. The budget numbers come from the spec (30 MB = 30 × 1024 KiB of `ps` RSS; CPU is `ps`'s decaying `%cpu`); a miss is reported, and becomes a Bug task (task §8 Known limit 3).
4. `check-x86.sh`'s "target not installed" message isn't covered by an automated test (it would uninstall a rustup target).
5. `make perf` with a Tunnel already up through the installed Helper (another Agent instance connected) ends with `did not quit` (Quit asks about the Tunnel); measure with no Tunnel up. A second Agent already running shows a second menu-bar item during the run.
6. `make perf` exits 2 on any failure (make's rule); the script's own 0/1/2 are visible as `Error 1` / `Error 2` (D2).
7. check-bundle walks regular files only; a symlinked Mach-O in the bundle is not followed (`codesign --verify --strict` rejects symlinks out of the bundle).
8. The stub-based budget tests check the script's arithmetic and report; the release Agent's real numbers come from a `make perf` run, not from `make test` (D4).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| DF1 `docs/03-backlog/tasks/p01-mvp/017-…make-perf.md` §2 last-but-one bullet and AC4/AC5 (orchestrator) | "Exit 1 on a budget miss, 2 on a setup error." / "it exits 1" / "`make perf` over SSH … exits 2" | "`scripts/app-perf.sh` exits 1 on a budget miss, 2 on a setup error (`make perf` exits 2 on either: make's rule)" |
| DF2 same doc §4c "Platform code" (orchestrator) | "none in the product; build settings and scripts only." | "none in `platform/`; the Agent gains the hidden `--perf-quit-after-secs` flag (the Quit path) and the `perf-selftest` feature (off in the product)" |
| DF3 `docs/01-technical-specs/07-coding-standards/app.md:139` | "`make bundle` builds a launchable `.app` (ad-hoc signed) from the release build;" | "`make bundle` builds a launchable `.app` (ad-hoc signed) from release builds for `aarch64-apple-darwin` and `x86_64-apple-darwin`, joined with `lipo -create` into universal binaries; the deployment target is macOS 13.0 (`.cargo/config.toml` `[env]`, Info.plist `LSMinimumSystemVersion`) and `check-bundle.sh` checks both archs and `minos 13.0` of each Mach-O; `make perf` (human-run, not in `check`) measures the bundled Agent's idle RSS and CPU;" |
| DF4 `app.md:169-170` hidden flags | "Test-only hidden flags (closed list): `agent --self-test-quit`, `agent --timeout-ms <50..=60000>`, … each of the first three sets a deadline … or triggers the existing Quit path" | adds `agent --perf-quit-after-secs <1..=3600>` (`make perf`: sends the existing Quit that many seconds after start) after `--self-test-quit`, "first three" → "first four"; new sentence: "The `perf-selftest` feature (not default; `make build` and `make bundle` pass no feature) adds one env var, `OCUI_PERF_SELFTEST_BUSY=1`, which starts a busy thread for the `make perf` self-test." |
| DF5 `app.md` Layout `scripts/` line | "check-tools.sh, check-workers.sh, app-test.sh, app-related.mjs, app-security.sh," | "check-tools.sh, check-workers.sh, check-x86.sh, app-test.sh, app-related.mjs, app-security.sh, app-perf.sh," |
| DF6 `app.md` Layout | (none) | `.cargo/config.toml  MACOSX_DEPLOYMENT_TARGET = 13.0 for every build` row |
| DF7 `README.md:93` | "`make bundle      # target/release/bundle/OpenConnect UI.app, ad-hoc signed; checks its Info.plist`" | "`make bundle      # target/release/bundle/OpenConnect UI.app: universal (arm64 + x86_64), macOS 13+, ad-hoc signed; checks its Info.plist, archs and minos`" |
| DF8 `README.md:105` | "`bundle`, `sign`, `notarize`. `make check` (fmt check, clippy, cargo check, tests with coverage, security)" | "`bundle`, `perf`, `sign`, `notarize`. `make check` (fmt check, clippy, cargo check on the host and for `x86_64-apple-darwin`, tests with coverage, security)" |
| DF9 `README.md` | (none) | new section "Supported Macs and the idle budget": macOS 13+, Apple Silicon and Intel, one universal bundle; `make perf` (what it does, budget, exit codes, needs a GUI session, `Error 1`/`Error 2`) |
| DF10 tech spec `openconnect-ui-technical-specification-v01.md` §8 first bullet | "`make check`: fmt, clippy `-D warnings`, `cargo check`," | "`make check`: fmt, clippy `-D warnings`, `cargo check` (host and `x86_64-apple-darwin`)," + new bullet "`make perf` (human-run, not in `check`): idle budget of the bundled Agent." |
| DF11 `Makefile` help of `typecheck` / `bundle` | "cargo check --workspace --all-targets --all-features" / "from the release build" | "…, then the same for x86_64-apple-darwin (scripts/check-x86.sh)" / "from release builds for both Mac targets, joined with lipo" |
| DF12 `packaging/bundle.sh`, `check-bundle.sh` header comments | "from the release build" / item list | the two-target source, the lipo step; the new items in the closed list |

## Step-by-Step Instructions

1. Config: `rust-toolchain.toml` targets; `.cargo/config.toml` `[env]`.
2. CF tests (red), then confirm green.
3. check-bundle: BC fixture builder (`cc` once per process, `OnceLock<TempDir>`), new rows (red), extend `check-bundle.sh` (green).
4. `bundle.sh` two-target + lipo; Makefile `bundle`.
5. `check-x86.sh` + PC x86 tests (red/green); Makefile `typecheck`.
6. cli flag + unit tests; tray `quit_due` + `quit_at`; main wiring; PC end-to-end quit test.
7. `perf-selftest` feature, module, unit tests; main wiring.
8. `scripts/app-perf.sh` + PC stub tests, busy test, `make perf` SSH test, make help/check test; Makefile `perf`.
9. Docs (DF3–DF12).
10. Runs: `make x CMD="cargo fmt --all --check && cargo clippy -p agent --all-targets --all-features --locked -- -D warnings && cargo nextest run -p agent --all-features --locked -E 'binary(bundle_check) | binary(perf_check) | binary(build_config) | test(perf_selftest) | test(cli::tests) | test(tray::tests)'"`, `bash scripts/check-x86.sh`, `make bundle`, `make perf`, `make security`, `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G10 each have threat line, allow-list, refusing default branch and exit code; unknown-construct tests use test-defined values (`TestOnlySession`, `TestOnlyValue`, a 3-slice binary) |
| 2 Kinds | pass | arch set closed ({x86_64, arm64}); load commands: LC_BUILD_VERSION accepted, LC_VERSION_MIN_* and absence refused; session names: only `Aqua`; ps fields: two numeric shapes; perf arg forms: two |
| 3 Locks | N/A — no lock | `perf` stays outside the heavy-run lock list (`grep -n "LOCK" Makefile`: check, test, test-related only) |
| 4 Tests | pass | every AC (6), §8 (3 + limits), §9b (4), §13 (6) line has a row; human-run steps have Commands-run rows |
| 5 Known limits | pass | 8 limits; task §8 already has 1–3; 4–8 are new → task doc §8 needs them (orchestrator, with DF1/DF2) |
| 6 Siblings | pass | `grep -rn "target/release" crates packaging scripts Makefile` → sign.sh, notarize.sh, helper-install; `grep -n "Quit" ui/tray.rs` → self_test_quit path; all rows in _Siblings_ |
| 7 Doc fixes | pass | `grep -rn -e "make bundle" -e "release build" -e "Test-only hidden flags" -e "LSMinimumSystemVersion" -e "make help" docs/01-technical-specs docs/00-requirements README.md` → app.md:139, app.md:169, README.md:93, :105; tech spec §8 read by hand; all in DF table |
| 8 Outbound order | N/A — no outbound call or job | — |
| 9 Stale text | pass | no open decision left: D1–D5 are choices for the reviewer to confirm; round 1 |
