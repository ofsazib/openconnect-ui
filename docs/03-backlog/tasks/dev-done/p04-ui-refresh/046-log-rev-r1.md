# 046 — review, round 1

verdict: FAIL
mode: normal
pass_sha: 4163617aed2c3c99fba934b6f9ed7f2f532c61d4

Full gate not run, by policy. Run level quick: `test-related` not run (spawn prompt); scoped to the diff via the new tests, lint and types.

## 4.0 reuse check (app)

- reuse: no
- reason: the raw report has 8 failed or errored test(s) (condition 5)
- retried: (none)

## Tests

- 4.1: `cargo fmt --all --check`, `cargo clippy -p ocui-core -p agent --all-targets --all-features -D warnings`: clean. New/changed tests: ocui-core 29/29 pass (dock T1–T11, T41, codec T12–T14, settings T16, dock_tests T20–T26); agent 20/20 pass (T17–T19, T27–T40 incl. T38, platform::dock unit tests); codec + settings_model::tests + app_settings_store 52/52 pass (T15 round trip, v4 exact-text rows).
- 4.2: not run (run level quick).
- Plan review r1 F1–F8: all reflected (ADR 0018 verbatim, ADR 0016 status only, codec/settings_view docs, architecture.md :19/:57-58, register row + change-log line, Known limit 11, `dock_delegate_missing` branch, stale text).
- `make security`: exit 2, only `gitleaks (commits)` (2 findings on `origin/task/034.05-*`); semgrep `No issues found`, cargo-audit/deny/osv clean; `gitleaks git --log-opts=origin/dev..HEAD .` → no leaks (20 commits).

## Findings

### F1 — G1 quit-reason parse reads only the `'why?'` parameter and has no test on a real descriptor

`crates/agent/src/platform/dock.rs:166-180` (`quit_reason`). The `'quit'` Apple event is a message from another local process (AGENTS.md: validated like external input; baseline: each new local IPC message has a validation test). T11 tests only `quit_kind(Option<u32>)`; nothing runs `quit_reason` on an `NSAppleEventDescriptor`, so the claims in ADR 0018:12 and app.md:89 ("except for a logout, restart or shutdown") rest on an untested read. `quit_reason` calls only `paramDescriptorForKeyword:`; widely used Cocoa code reads the reason with `attributeDescriptorForKeyword:kAEQuitReason` (AERegistry.h:613 calls it a parameter). If the system sends it as an attribute, every logout, restart or shutdown with a Tunnel up shows the Quit question and stalls the logout. Today AppKit terminates the app, so this would be a regression on the shutdown path. Reproduced with a Swift probe that builds real `'aevt'/'quit'` descriptors and runs the same calls (`paramDescriptorForKeyword:` + `enumCodeValue`) through the same System list.
Fixed looks like: `quit_reason` reads the attribute first, then the parameter (each coerced via `enumCodeValue` or `typeCodeValue`). Add a unit test in `platform/dock.rs` that builds descriptors with `appleEventWithEventClass:eventID:targetDescriptor:returnID:transactionID:` and asserts each shape below → its `QuitKind`. Add a QA row: logout with a Tunnel up → no Quit question. Class: boundary parse of a local-process message, untested at the OS type. needs permanent test.

| shape (reason `rlgo`, also `shut`/`rest`/`quia`) | result                      |
| ------------------------------------------------ | --------------------------- |
| parameter, typeType                              | Some('rlgo') → System       |
| parameter, typeEnumerated                        | Some('rlgo') → System       |
| attribute, typeType                              | None → User (misclassified) |
| attribute, typeEnumerated                        | None → User (misclassified) |
| no reason                                        | None → User (correct)       |

Probe (Swift, mirrors `quit_reason`):

```swift
let e = NSAppleEventDescriptor.appleEvent(withEventClass: code("aevt"), eventID: code("quit"), targetDescriptor: nil, returnID: AEReturnID(kAutoGenerateReturnID), transactionID: AETransactionID(kAnyTransactionID))
e.setAttribute(NSAppleEventDescriptor(typeCode: code("rlgo")), forKeyword: code("why?"))
e.paramDescriptor(forKeyword: code("why?"))  // nil → quit_reason None → QuitKind::User
```

## Probes (new or differing from the impl log)

| probe                                                                                                                                                                                                                                                                                                                                                  | result                                                                                                                                                                                                                                                                             |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P-a Toggle end to end through the controller + real `SettingsStoreRepo` (temp test copied from hotkey_flow): open Settings → toggle enabled → `SetShowInDock(false)` → disabled while in flight → snapshot → `show_in_dock()` false, file `show_in_dock = false`, `schema_version = 4`; two `SetShowInDock(true)` while in flight → one job, ends true | pass                                                                                                                                                                                                                                                                               |
| P-b quit reason shapes (F1 table)                                                                                                                                                                                                                                                                                                                      | attribute shapes → User (F1)                                                                                                                                                                                                                                                       |
| P-c `gitleaks git --log-opts=origin/dev..HEAD .`                                                                                                                                                                                                                                                                                                       | no leaks                                                                                                                                                                                                                                                                           |
| P1–P13 plan matrix                                                                                                                                                                                                                                                                                                                                     | covered by the named tests, all run green above (P7, P8 by construction: `open_windows` reads the five fields; `sync` only with `Some(controller)`)                                                                                                                                |
| `unsafe` review `platform/dock.rs` (9 blocks + define_class)                                                                                                                                                                                                                                                                                           | each has SAFETY; fn-pointer transmute to `Imp` with matching `@@:@` / `B@:@` encodings (tested); `dock_menu_imp` returns +0 from a main-thread thread_local; handler kept alive by `DockGuard` until the quit handler is removed; `DockGuard`, `MacDockPresence` are `!Send` (T38) |
| G2 siblings ⌘⇧Q, ⌥⌘Q, ⌃Q, bare q, ⌘E, `qq`, Escape, dead key, released, repeat, recording                                                                                                                                                                                                                                                              | None (T36 tables)                                                                                                                                                                                                                                                                  |

## Non-blocking notes

- accept: T33 injects `AppSettingsDone` directly instead of sending `SetShowInDock` as its plan row says; probe P-a ran the full path green.
- accept: T22–T26 live in `settings_model/dock_tests.rs`, not `tests.rs` as the plan names them; same assertions.
- defer (follow-up task): ⌘W/⌘Q use `key_without_modifiers`, so on a non-Latin layout (e.g. Russian `ц`) they give no command, whereas AppKit key equivalents fall back to Latin.
- accept: the Dock menu shows AppKit's own Quit next to "Quit OpenConnect UI"; both take the Quit path (cosmetic).
- accept: after `finish` drops `DockGuard`, a `'quit'` has no handler (AppKit's was replaced) while the process exits.
- accept: register FR-MENU-003 still `Planned`; the orchestrator updates it at merge.

## Commands run

| command                                                                                                                                                                                                                                                                                           | exit                                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| `git fetch origin`                                                                                                                                                                                                                                                                                | 0                                       |
| `git diff --stat origin/dev...HEAD`, `git diff origin/dev...HEAD -- <paths>`                                                                                                                                                                                                                      | 0                                       |
| `node scripts/test-evidence.mjs check --app app --task-doc …046-….md`                                                                                                                                                                                                                             | 1 (reuse: no)                           |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core -E '<046 tests>' && cargo nextest run -p agent --lib --test app_settings_worker --test settings_flow --test menu_flow -E '<046 tests>'"` | 0                                       |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(settings::codec) \| test(settings_model::tests)' --test app_settings_store --lib"`                                                                                                                                                           | 0                                       |
| `swiftc -O /tmp/rev046/probe.swift && ./probe` (F1)                                                                                                                                                                                                                                               | 0                                       |
| `make security`                                                                                                                                                                                                                                                                                   | 2 (gitleaks commits only, other branch) |
| `gitleaks git --log-opts=origin/dev..HEAD .`                                                                                                                                                                                                                                                      | 0                                       |
| `make x CMD="cargo nextest run -p agent --test zz_rev046_probe -E 'test(rev046)'"` (temp file, deleted)                                                                                                                                                                                           | 0                                       |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                                                                                    | 0                                       |
