verdict: FAIL
mode: normal
pass_sha: b800640

# 032 — code review, round 2

run: quick · security_sensitive · base origin/dev · round 2 (re-check of every round-1 finding, normal and security).
The full gate was not run, by policy. Run level quick: no preflight, no test-related. No
.test-evidence files exist, so the orchestrator told me to rerun the new tests myself. I ran them through `make x`.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests / 4.2

- ocui-core `test(/killswitch::/)`: 41 run, 41 passed (T1 golden, T1c `dhcp_lines_never_pass_out_to_any`, P3, T4 `lan_net_allow_list`, T4b `lan_set_drops_public_networks`).
- helper `test(/killswitch/) | binary(install_script) | binary(killswitch_e2e) | binary(hostile)`, run 1 (15-min host load average 34.6 on 12 cores, from another worktree): 76 run, 72 passed, **4 failed**: `killswitch_e2e::off_during_arm_on_a_second_connection` (T45, race test, 15.1 s), `killswitch_e2e::pfctl_argv_holds_no_profile_value` (14.1 s), `install_script::install_version_deadline_refuses_and_kills_the_fake`, `install_script::install_refuses_missing_or_wrong_openconnect`. Each one rerun alone once: pass. The same batch rerun at a lower load: 76/76. Then 3 × killswitch_e2e under a synthetic CPU load: 9/9 each time.
- T43b `failed_worker_start_reports_the_state_file`, T30 `uninstall_flushes_anchor_and_deletes_state` and `uninstall_releases_only_a_well_formed_token`: pass.
- crates/it: fmt check, clippy `-D warnings`, `cargo test --lib` 29/29 (preflight `KillSwitchCleared` / `KillSwitchChanged` → 5): pass. fmt + clippy of ocui-core and helper: pass.
- `make security`: exit 0.
- 4.2 test-related: not run (run level quick).

## Round-1 findings re-checked

| finding                        | status                                                                                                                                                                                                                         |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| normal F1 / sec F3 (boot case) | fixed. Real `helper-install.sh uninstall` with stubs and the real `/usr/sbin/sysctl` (upper case): `-X 123` for a lower- or upper-case file; refused for 6 sibling shapes, under both C and en_US.UTF-8 locales (probes below) |
| normal F2 (crates/it)          | fixed. clippy, fmt and lib tests of crates/it pass                                                                                                                                                                             |
| normal F3 (process)            | applied (032-log-proc-r1.md); the T18 and T26 names are now right                                                                                                                                                              |
| sec F1 (LAN public ranges)     | fixed by construction. `from_iface` is the only constructor (grep). Probes below: 20 shapes, every public, CGNAT, benchmark, 6to4, mapped and short-prefix one refused                                                         |
| sec F2 (DHCP to any)           | fixed. Four fixed directional `no state` lines; out only to 255.255.255.255:67 and ff02::1:2:547. `pfctl -nf` parses the armed and safe rule sets (exit 0)                                                                     |
| sec note (thread spawn)        | fixed (T43b)                                                                                                                                                                                                                   |

## Findings (most severe first)

### F1 — Race test T45 `off_during_arm_on_a_second_connection` failed in the batch (race tests are never flakes)

- Where: `crates/helper/tests/killswitch_e2e.rs:324`. The Helper binary under test runs with `TunnelConfig`'s production `arm_wait: ARM_WAIT` (12 s; `crates/helper/src/tunnel/mod.rs:162`, `lib.rs:95/132`), but the fake-pf budget is `TEST_BUDGET` (30 s; `crates/helper/src/killswitch.rs:52`). Under host load, the gated arm plus the fake `pfctl` spawns plus conn B's handshake can take more than 12 s. The start task then gives up (`KillSwitchFailed`) and the `Connecting` assertion at :336 fails.
- Reproduced: 1 of 3 batch runs. T45 failed after 15.1 s, and `pfctl_argv_holds_no_profile_value` after 14.1 s. Both durations fit the 12 s `ARM_WAIT` plus start-up. Both passed alone, and passed in 2 later batches. I did not capture the failing assertion text. The 12 s cause is inferred from the durations and the config, not observed.
- Rule: AGENT-RULES _Who runs what_ says a concurrency or race test that fails here is a FAIL even if it passes alone.
- Fixed looks like: the debug-build Helper with `--test-killswitch-dir` uses an arm wait no shorter than its pf budget (for example `TEST_BUDGET` plus a margin), through a debug-only flag or a `KillSwitchConfig::Test`-driven `arm_wait`. T45 then passes or fails on the ordering, not on wall-clock time. Also add a T45 assertion that names the reply when it is not `Connecting`, so a later failure shows why.
- Class: a test that uses a production deadline while its fakes get a longer test budget, so a race test depends on host load.

| shape                                             | result                         |
| ------------------------------------------------- | ------------------------------ |
| T45 in the batch, load avg ~35                    | FAIL (15.1 s)                  |
| T29 `pfctl_argv_holds_no_profile_value`, same run | FAIL (14.1 s), not a race test |
| T45 alone                                         | pass (0.8 s)                   |
| T45 in the batch, load avg ~8–12                  | pass                           |
| killswitch_e2e × 3 under 36 CPU burners           | 9/9 each                       |

## Probes (new; the plan's P22–P25 are covered by the tests I reran)

| probe                                                                           | result                                                                                      |
| ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| LanNet 10.9.8.7/8, 172.16/12, 172.31/13, 169.254.169.254/32, 10.0.0.1/32        | accepted (inside the list)                                                                  |
| LanNet 100.64/24, 192.0.0/24, 198.18/15                                         | refused                                                                                     |
| LanNet ::ffff:192.168.1.5/120, ::ffff:10.0.0.5/112, 2002:c0a8:105::/48          | refused                                                                                     |
| LanNet fd00::/8, fc00::/7, fec0::/10, ::/16, 10.0.0.1/1, 192.168.1.5/0          | refused                                                                                     |
| LanNet fe80::/16, febf:ffff::/32                                                | accepted                                                                                    |
| lan_set of 40 private nets                                                      | 16 (capped)                                                                                 |
| `pfctl -nf` armed (v4+v6 gateways, v4+v6 LAN) and safe rule text                | exit 0, parsed                                                                              |
| uninstall: lower-case file / upper-case file, real sysctl (C and UTF-8 locales) | `-X 123`, no stale_token                                                                    |
| uninstall: other boot, trailing space, `\r`, G at the end, g/G, sysctl 2 lines  | no `-X`, stale_token (both locales)                                                         |
| state matrix                                                                    | round 2 changes no route, peer check or command; hostile binary 100% pass in 2 of 3 batches |

## Non-blocking notes

- accept (flag: guard): with `allow_lan`, a hostile network can hand out a private subnet (for example 10.0.0.0/8) that overlaps the VPN's internal networks. Traffic to those addresses then goes on-link, outside the Tunnel (TunnelCrack LocalNet against private ranges). The G1 threat line excludes it ("does not protect against a hostile host inside a private LAN"), but Known limit 23 does not say it to the user. Defer a one-line Known limit to the orchestrator.
- accept: `pass in quick inet proto udp from any port 67 to any port 68 no state` admits unsolicited inbound UDP to port 68 from any host. It is inbound only and opens no state, so nothing goes out.
- flake (not a finding, needs a known-failures row or a follow-up): `install_script::install_version_deadline_refuses_and_kills_the_fake`, `install_script::install_refuses_missing_or_wrong_openconnect` and `killswitch_e2e::pfctl_argv_holds_no_profile_value` failed under load and passed alone. None is a race test. The last one has F1's cause.
- note: `claims-scan` lists 227 lines. Round 2's claim lines (addr.rs module doc, the rules.rs item 4/4c and its "no DHCP line passes out to a unicast address", helper-install.sh:19-22 and :404-407, killswitch.rs spawn_with doc) are cleared by T4/T4b, T1/T1c, T30 and T43b, and by my probes above.

## Commands run

| command                                                                                                                                 | exit          |
| --------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| git fetch origin; git pull                                                                                                              | 0             |
| node scripts/test-evidence.mjs check --app app --task-doc <032 task doc>                                                                | 1 (reuse: no) |
| make tools-up                                                                                                                           | 0             |
| make x CMD="cargo nextest run -p ocui-core -E 'test(/killswitch::/)'"                                                                   | 0             |
| make x CMD="cargo nextest run -p helper -E 'test(/killswitch/) \| binary(install_script) \| binary(killswitch_e2e) \| binary(hostile)'" | 100 (4 fail)  |
| make x CMD="cargo nextest run -p helper -E '<each failed test alone>'" (×4)                                                             | 0             |
| make x CMD="cargo nextest run -p helper -E 'binary(killswitch_e2e) \| binary(install_script) \| binary(hostile)' --no-fail-fast"        | 0             |
| same batch as run 1, --no-fail-fast                                                                                                     | 0             |
| make x CMD="cargo nextest run -p helper --test killswitch_e2e" × 3 under CPU load                                                       | 0             |
| make x CMD="cargo test -p ocui-core --test zz_probe_032_rev2 -- --nocapture" (temp probe, deleted)                                      | 0             |
| /sbin/pfctl -nf <armed rules>; /sbin/pfctl -nf <safe rules>                                                                             | 0; 0          |
| bash packaging/helper-install.sh uninstall --prefix <tmp> (16 probe variants, stubs, real sysctl)                                       | 0             |
| make x CMD="cargo fmt --check; clippy ocui-core+helper; fmt+clippy crates/it; cargo test crates/it --lib"                               | 0             |
| make security                                                                                                                           | 0             |
| node scripts/claims-scan.mjs                                                                                                            | 0             |
