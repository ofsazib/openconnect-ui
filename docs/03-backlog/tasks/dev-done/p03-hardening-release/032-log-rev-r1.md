verdict: FAIL
mode: normal
pass_sha: ce23eb1

# 032 — code review, round 1

run: quick · security_sensitive (a separate security reviewer runs in parallel) · base origin/dev.
I reviewed ce23eb1. Its code is the same as 0b99800 and 7858b26; the commits after 7858b26 change
only the task logs. The full gate was not run, by policy. Run level quick: I ran no tests, no
preflight and no test-related. As evidence I used the implementer's _Commands run_ rows (impl log
rows 10–23). I also ran one type check of `crates/it`, a workspace the main gate never builds and
that the impl log lists under _Not run_.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1); a security_sensitive task never gets reuse
- retried: (none)

## New tests / 4.2

- New tests: not run (quick). Evidence: impl log rows 13–15 and 19–22, all exit 0 at 0b904c4 and 7858b26. Race test T45 `off_during_arm_on_a_second_connection`: not run (quick); passed in row 15 and row 22.
- 4.2 test-related: not run (run level quick).
- Test table: every named test exists except two names that drifted (F3).

## Earlier plan findings (by id, 032-log-rev-r1-plan2.md)

| id              | status                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R1 Degraded     | fixed. `KillSwitchStatus::Degraded` is on the wire as a closed enum (mod.rs test, T12). `Controller::status()` returns `Degraded` unless the rules are loaded and a token is held. Menu line `Kill switch not applied — traffic may leak` with the error icon and the escape item (T32). The binary path is covered by `restart_with_failing_pfctl_still_serves` (`-E` and `-f` rows, Status and the first stream event). |
| R2 sysctl guard | fixed. Plan G4 is now a closed list. `SYSCTL_BOOT_ID` is a const and `run_fixed` clears the environment. T17b `boot_id_runner` covers argv, env, the refused outputs, the stall and reaping. T7b `boot_id_parse` (accepts upper case). `<dir>/sysctl` is the test seam.                                                                                                                                                   |
| R3 wording      | applied (lib.rs:1-9 now says three programs).                                                                                                                                                                                                                                                                                                                                                                             |

## Findings (most severe first)

### F1 — Uninstall never releases the same-boot pf token on a real Mac: case mismatch in the boot id

- Where: `packaging/helper-install.sh` `release_kill_switch` (the `boot_id` regex and `[ "$now" = "$boot" ]`), together with `crates/core/src/killswitch/state.rs` `BootId::parse` (it stores the id in lower case).
- What: on macOS, `sysctl -n kern.bootsessionuuid` prints the UUID in upper case (checked on this host: 1 line with `[A-F]`, none with `[a-f]`). The Helper's `BootId::parse` lowercases the id, so `killswitch.toml` always holds `boot_id = "<lower-case>"`. The script's regex accepts only lower-case hex, and the script compares the file's value byte for byte with the raw upper-case sysctl output. They never match. Every uninstall prints `stale_token` and skips `pfctl -X`, so pf keeps one enable reference (pf stays enabled) until reboot. §2 ("release a same-boot token") and the script's header claim (line 19) are not delivered. T30 passes only because its stub sysctl prints the lower-case `BOOT` const, a shape a real Mac never produces. The Rust side (`settle_file_token`, `clear`) is not affected: both of its sides go through `BootId::parse`.
- Reproduced: I ran the real `helper-install.sh uninstall --prefix <tmp>` with a stub `launchctl`, a stub `<prefix>/sbin/pfctl` and a `<prefix>/usr/sbin/sysctl` that runs the real `/usr/sbin/sysctl -n kern.bootsessionuuid`. The state file was written as the Helper's `encode` writes it (lower-case boot_id, `token = "123"`). Log: `print …`, `pfctl -a com.apple/250.dev.ofsazib.openconnect-ui -F rules`, and no `-X`. stderr says `stale_token`.
- Fixed looks like: compare case-insensitively (for example `now=$(… | tr 'A-F' 'a-f')`, or a regex that accepts `[0-9a-fA-F]` and normalises both sides), plus a T30 row whose stub sysctl prints the upper-case UUID while the file holds the lower-case one, expecting `pfctl -X 123`.
- Class: two parsers of one external value that disagree on its canonical form (Rust `BootId` vs the shell regex).
- needs permanent test. Probe (bash, from the repo root):
  ```
  P=$(mktemp -d); mkdir -p "$P/bin" "$P/pre/sbin" "$P/pre/usr/sbin" "$P/pre/Library/Application Support/dev.ofsazib.openconnect-ui"
  printf '#!/bin/bash\nprintf "%%s\\n" "$*" >> "$STUB_LOG"\ncase "$1" in print) exit 113;; *) exit 0;; esac\n' > "$P/bin/launchctl"
  printf '#!/bin/bash\nprintf "pfctl %%s\\n" "$*" >> "$STUB_LOG"\n' > "$P/pre/sbin/pfctl"
  printf '#!/bin/bash\necho 0D4A3C4E-8B1F-4C2A-9E3D-5F6A7B8C9D0E\n' > "$P/pre/usr/sbin/sysctl"
  chmod +x "$P/bin/launchctl" "$P/pre/sbin/pfctl" "$P/pre/usr/sbin/sysctl"
  F="$P/pre/Library/Application Support/dev.ofsazib.openconnect-ui/killswitch.toml"
  printf 'token = "123"\nboot_id = "0d4a3c4e-8b1f-4c2a-9e3d-5f6a7b8c9d0e"\n' > "$F"; chmod 600 "$F"
  STUB_LOG="$P/log" PATH="$P/bin:$PATH" bash packaging/helper-install.sh uninstall --bundle-id dev.ofsazib.openconnect-ui --prefix "$P/pre"
  grep -c 'pfctl -X 123' "$P/log"   # expected 1, got 0
  ```

| shape                                                                     | result                                                                           |
| ------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| file lower case (as the Helper writes it), sysctl upper case (real macOS) | no `-X`, `stale_token` (bug)                                                     |
| file upper case, sysctl upper case                                        | no `-X` (the regex takes lower case only)                                        |
| file lower case, sysctl lower case (T30's stub)                           | `-X 123`                                                                         |
| file `boot_id` missing                                                    | no `-X` (correct)                                                                |
| Rust `clear` / `settle_file_token`, sysctl upper case                     | release (both sides go through `BootId::parse`; covered by T7b's upper-case row) |

### F2 — `crates/it` no longer compiles (exhaustive matches over `Request` / `Reply` and the `Reply::Status` fields)

- Where: `crates/it/src/fake_helper.rs:26` (`kind` has no `Request::KillSwitchOff {}` arm), `crates/it/src/preflight.rs:38` (`verdict` has no arm for `Reply::KillSwitchCleared {}` or `Reply::KillSwitchChanged {..}`) and `crates/it/src/scenario.rs:297` (the `Reply::Status { state: … }` pattern does not mention `kill_switch`).
- What: the implementer edited `crates/it`, a separate workspace (`exclude = ["crates/it"]`), but did not build it (impl log _Not run_). Its class sweep ran the compiler over the main workspace only. `make it` cannot build.
- Reproduced: `make x CMD="cargo check --manifest-path crates/it/Cargo.toml --all-targets --offline"` failed with E0027 at scenario.rs:297, E0004 at preflight.rs:38 and E0004 at fake_helper.rs:26 (`could not compile ocui-it (lib)` and `(lib test)`).
- Fixed looks like: add the arms and `..` (preflight: both new replies → `Verdict::BadReply`; fake_helper: `"KillSwitchOff"`; scenario: `Reply::Status { state: TunnelState::Idle {}, .. }`), and a _Commands run_ row with that `cargo check` exiting 0.
- Class: protocol enum widened; exhaustive matches outside the gated workspace.

| shape                                            | result                 |
| ------------------------------------------------ | ---------------------- |
| `fake_helper::kind` (Request)                    | E0004                  |
| `preflight::verdict` (Reply)                     | E0004                  |
| `scenario.rs:297` Status pattern                 | E0027                  |
| `teardown.rs:103` Status pattern                 | ok (`..` added)        |
| `scenario::profile_input` (ProfileInput literal) | ok (both fields added) |

### F3 — [process] Two Test table rows name tests that do not exist

- (5) a log row is wrong. `032-log-plan.md` T18 names `platform::state_file::tests::refused_file_and_dir_shapes`. The code has `refused_file_shapes`, `refused_dir_shapes` and `write_path` (crates/helper/src/platform/state_file_tests.rs:45, :98, :123). T26 names `restart_with_failing_load_reports_degraded`. That case is the `"f"` iteration of `restart_with_failing_pfctl_still_serves` (crates/helper/tests/killswitch_e2e.rs:146). The assertions are there. Only the names in the `pass (0b904c4)` rows are wrong.
- Closes it: in `032-log-plan.md`, set the T18 test cell to `state_file_tests::{refused_file_shapes, refused_dir_shapes, write_path}`, and the T26 cell's `restart_with_failing_load_reports_degraded` to `restart_with_failing_pfctl_still_serves (key "f")`.

## Probes (new; the plan's matrix P1–P21 is covered by the implementer's tests, not re-run at quick)

| probe                                                               | result                                                  |
| ------------------------------------------------------------------- | ------------------------------------------------------- |
| real `sysctl -n kern.bootsessionuuid` format on this Mac            | upper-case 8-4-4-4-12 hex                               |
| uninstall with lower-case file and upper-case sysctl                | no `-X` (F1)                                            |
| uninstall with upper-case file and upper-case sysctl                | no `-X` (F1)                                            |
| uninstall with lower case on both sides                             | `-X 123`                                                |
| `cargo check` of crates/it                                          | 3 compile errors (F2)                                   |
| on_click of `kill_switch_off` while the item is absent (code)       | refused by the `view().item(id)` check before the match |
| Status when the switch is restored after a failed `-E` (code + T26) | `Degraded`; a failed `WriteState` alone → `Active`      |
| `KillSwitchOff` racing an arm (T45 evidence)                        | flush after load, `Inactive`                            |

## Non-blocking notes

- accept (flag: guard widening): DHCP and DHCPv6 rules pass `sport 68 → any host dport 67` and `546 → any:547`. Since 10.14, macOS lets non-root processes bind ports below 1024, so any app can reach any host on UDP 67/547 outside the Tunnel. The spec's closed list allows it. A later tightening could limit the destination to broadcast, LAN or link-local.
- defer (named task: none yet; for the orchestrator): when the state directory is `DirRefused` and no state file exists, the Helper restores the safe rules on every start, and `KillSwitchOff` cannot clear this past a restart (nothing is deleted). It is plan-approved fail-closed behaviour (D25, T10e), but no Known limit says the internet is blocked at every boot until the directory is fixed. Suggest Known limit 22.
- defer: after a `Lagged` resubscribe (no `HelperDown`), the Agent keeps its kill-switch status, and the new subscription sends a first `KillSwitchChanged` only when the status is not `Inactive`. A lost `Inactive` event therefore leaves the menu saying `Kill switch on — internet blocked`. This errs on the safe side and is rare.
- defer / wording: the fingerprint probe (`tunnel/probe.rs:37`, `args::build`) gets no `--resolve`, so with DNS blocked a probe of the armed gateway's DNS-name host also fails. Known limit 11 names only "a server other than the armed gateway".
- accept: the `Status` reply can still say `Active` right after `KillSwitchCleared` (the worker answers, then publishes on `watch`). The stream event follows.
- accept: KF-006 and KF-007 are recorded as load flakes. They passed alone 3/3, and neither is a race test.
- note: `crates/it` aside, `make security` passed at 7858b26 (impl row 23). The claims list is cleared per impl log lines 71–81, except helper-install.sh:19, which F1 breaks in effect.

## Commands run

| command                                                                               | exit          |
| ------------------------------------------------------------------------------------- | ------------- |
| git fetch origin                                                                      | 0             |
| git diff origin/dev...HEAD (stat, per-path)                                           | 0             |
| node scripts/claims-scan.mjs                                                          | 0 (157 lines) |
| /usr/sbin/sysctl -n kern.bootsessionuuid (format and case only)                       | 0             |
| bash packaging/helper-install.sh uninstall --prefix <tmp> (3 probe variants, stubs)   | 0             |
| make tools-up                                                                         | 0             |
| make x CMD="cargo check --manifest-path crates/it/Cargo.toml --all-targets --offline" | 101           |
| node scripts/test-evidence.mjs check --app app --task-doc <032 task doc>              | 1 (reuse: no) |
