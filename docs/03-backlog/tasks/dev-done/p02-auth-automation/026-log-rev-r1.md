verdict: PASS
mode: normal
pass_sha: ea0d85d

# 026 — review, round 1

run: quick · security_sensitive · full gate not run, by policy; scoped to the diff (run level quick:
the reviewer runs no tests and no make test/check target, and reads the implementer's run as evidence).

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

Under `run: quick` this changes nothing: no tests are run by the reviewer. Evidence used: the impl
log row `cargo nextest ... ` → 0 (593 passed) at be132c2, plus clippy/fmt → 0 at be132c2.
`git diff --stat be132c2 HEAD` touches only the task's own log files (026-log-imp-r1, -orch, -plan,
-usage), so that run covers HEAD ea0d85d's code.

## New tests / 4.2

- New and changed tests: not run (quick); covered by the implementer's run above (filter includes
  `profile::`, `settings_model::`, `ipc::`, `openconnect::`, `platform::process::`, `tunnel::`,
  `ui::settings_view::`, `binary(profile_store|hostile|tunnel_e2e|vpnc_wrapper|settings_worker|menu_flow|profiles_startup)`).
- 4.2 test-related: not run (run level quick).
- Known: KF-003 (`boundaries.rs` quick-xml), KF-004 (gitleaks history) — not caused by this diff.

## Checks

| check                  | result | evidence                                                                                                                                                                                                                                                                                                                                         |
| ---------------------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 3 plan vs diff         | pass   | D1 (c)–D17 built as planned; Steps 1–10 present; T1–T32 exist with the rows the Test table names (read T13, T17, T19–T21, T24–T27 sources); deviations noted in impl log (T4 `1.1.1.1; id` → Whitespace; T7 header line) are harmless                                                                                                            |
| a AC1–AC4              | pass   | AC1 T5/T7/T8/T25 + profile_store T8/T11; AC2 T13/T15/T16/T17; AC3 T19/T20/T21 (both shells); AC4 T18, `git diff` shows no `Request`/`KNOWN_REQUESTS` line change; AC5 human QA (N/A holds)                                                                                                                                                       |
| a2 Test table complete | pass   | every §6, §8, §8b, §9b, §13 line has a row; §8b shapes present in T2/T4 (core), hostile T17 + T13 (Helper), T21 (wrapper)                                                                                                                                                                                                                        |
| b §13                  | pass   | all five lines covered; Guard tables (G1a, G1b, G2, G3, G4) have default-branch rows; ≥ 10 probes in the matrix                                                                                                                                                                                                                                  |
| c Out of scope         | pass   | no `/etc/resolver`, no DoH/DoT, no kill-switch code                                                                                                                                                                                                                                                                                              |
| d Invariants           | pass   | Helper command set unchanged (no new command; `Connect`/`ProbeFingerprint` keep existing malformed/oversize/version/peer rows); no credential touched; Validate at boundary: `RawDns` `deny_unknown_fields`, all keys required, sizes capped (4/8, 45 B / 1024→253 B) and frame cap; no new log lines                                            |
| e Provisioning         | N/A    | no provisioning                                                                                                                                                                                                                                                                                                                                  |
| f Spec match           | pass   | §F13 "per-profile DNS override"; spec terms (Profile, Helper, Tunnel) used                                                                                                                                                                                                                                                                       |
| g Standards            | pass   | clippy -D warnings 0 (impl evidence); one reasoned `allow(large_enum_variant)`                                                                                                                                                                                                                                                                   |
| h Security             | pass   | `make security` red only on KF-004; wrapper values restricted to `[0-9a-f:.]` / `[a-z0-9.-]` before reaching vpnc-script's unquoted heredoc/argv sinks (lines 630, 667, 687, 702–704, 712 of the pinned script); no glob or shell metachar survives                                                                                              |
| i Docs / claims        | pass   | `node scripts/claims-scan.mjs` → 123 lines; the non-log lines (wrapper header 11–16, 33, 50–57, 274; app.md:125; threat-model.md:41; task doc §2/§8/§14) each cleared by the impl log's table or by the probes below; vpnc-script reader claims re-read in `/opt/homebrew/etc/vpnc/vpnc-script` (INTERNAL_IP6_DNS not read in the Darwin branch) |

## Probes (reviewer, all new; wrapper run directly with a fake vpnc-script, `/bin/sh` = bash 3.2 and `/bin/dash`)

| probe                                                                                                                                                                                                                                  | expected                                          | result (both shells)                                                     |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- | ------------------------------------------------------------------------ |
| custom 9.9.9.9 + corp.example                                                                                                                                                                                                          | IP4_DNS, DEF_DOMAIN set; OCUI_* gone              | pass                                                                     |
| server mode, gateway IP4_DNS / DEF_DOMAIN                                                                                                                                                                                              | untouched                                         | pass                                                                     |
| server `1.1.1.1; id`, `$(id)`, `8.8.8.8\n`, `8.8.8.8\n9.9.9.9`, `8.8.8.8 9.9.9.9`, `8.8.8.8\t`                                                                                                                                         | exit 3 OCUI_DNS_0                                 | pass                                                                     |
| `0.1.2.3`, `239.1.1.1`, `255.255.255.255`, `256.1.1.1`, `1.1.1.1.`, `-1.1.1.1`, `9.9.9.9/32`, `9.0.0.0/8`                                                                                                                              | refused                                           | pass                                                                     |
| `223.1.1.1` (boundary)                                                                                                                                                                                                                 | accepted                                          | pass                                                                     |
| v6 expanded `0000:…:0001`, `fe80:`, `febf:`, `ff02:`, 9 groups, `/64` suffix                                                                                                                                                           | refused                                           | pass                                                                     |
| v6 `0001:…` (just outside ::/16), `fec0:…`                                                                                                                                                                                             | accepted, also in IP6_DNS                         | pass                                                                     |
| v6 dup differing only in case (`00FE`)                                                                                                                                                                                                 | refused (uppercase fails)                         | pass                                                                     |
| domain `;`, `$(id)`, backtick, `-x`, `x-`, `x..`, `a.com.`, `.a.com`, `*`, `?`, `[a]`, `Corp` (C and en_US.UTF-8), space, `a.b.c.1`, `123`, 64-byte label, 254-byte name, trailing `\n`, empty, `-`, `.`, backslash, `é` (C and UTF-8) | exit 3 OCUI_SEARCH_0                              | pass                                                                     |
| 63-byte label, 253-byte name, 8 domains, `xn--bcher-kva.example`                                                                                                                                                                       | accepted                                          | pass                                                                     |
| dup domain / gap / 9th / only `OCUI_SEARCH_1`                                                                                                                                                                                          | refused at that name                              | pass                                                                     |
| mode unset, `""`, `Custom`, `custom `, `custom\n`, `server*`                                                                                                                                                                           | refused OCUI_DNS_MODE                             | pass                                                                     |
| custom no server; custom domain only; server + DNS_0; server + SEARCH_0; server + DNS_1                                                                                                                                                | refused                                           | pass                                                                     |
| 4 servers ok; 5th; dup; gap; empty DNS_1                                                                                                                                                                                               | ok / refused                                      | pass                                                                     |
| unknown `OCUI_DNS_FOO`, `OCUI_SEARCH_X`, `OCUI_DNS_99`, `OCUI_DNS_5`, `OCUI_SEARCH_9`, `OCUI_DNS_00`                                                                                                                                   | passed through unread                             | pass                                                                     |
| custom, no domain, gateway DEF_DOMAIN + IP6_DNS + SPLIT_DNS                                                                                                                                                                            | DEF_DOMAIN and IP6_DNS unset, SPLIT_DNS untouched | pass                                                                     |
| routing `only` + DNS custom                                                                                                                                                                                                            | both applied                                      | pass                                                                     |
| every reason (pre-init … attempt-reconnect)                                                                                                                                                                                            | same DNS values                                   | pass                                                                     |
| hostile `PATH=/tmp/evil`, inherited `IFS=.`                                                                                                                                                                                            | wrapper resets; runs correctly                    | pass                                                                     |
| core ↔ wrapper agreement (code read of `DnsServer::parse`/`env_value`, `SearchDomain::parse` vs `check_server`/`check_domain`)                                                                                                         | every core-accepted value passes the wrapper      | consistent (reserved lists, 253/63 caps, last-label rule, lowercase LDH) |

State matrix (security_sensitive): `Connect` (password, cookie) and `ProbeFingerprint` × invalid DNS →
`Malformed`, nothing spawned (hostile T17 loops all three bodies); valid × Idle → T16; busy states
unchanged. Not re-run (quick); matches the impl log.

## Findings

None blocking.

## Notes (non-blocking)

- accept: `DnsInput`'s `Debug` prints the raw `mode` string (unvalidated, from file or wire); same
  pattern as 025's `RoutingInput`, not personal data.
- accept: vpnc-script's Darwin branch also adds the search domains as `SupplementalMatchDomains`
  (line 704); with `OverridePrimary` set it doesn't change Known limit 1. QA (§11) will see it in
  `scutil --dns`.
- defer (orchestrator): requirements register row FR-NET-002 still `Planned` — updated at merge
  per the loop, not by the task.

## Commands run

| command                                                                                                                | exit                               |
| ---------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| git fetch origin                                                                                                       | 0                                  |
| git diff --stat origin/dev...HEAD; git diff origin/dev...HEAD -- (wrapper, dns.rs, wire, env, process, settings, docs) | 0                                  |
| node scripts/test-evidence.mjs check --app app --task-doc …/026-per-profile-dns-servers-and-search-domains.md          | 1 (reuse: no)                      |
| git diff --stat be132c2 HEAD; git rev-list --count HEAD..origin/dev (0)                                                | 0                                  |
| node scripts/claims-scan.mjs                                                                                           | 0                                  |
| grep on /opt/homebrew/etc/vpnc/vpnc-script (DNS readers, lines 606–716)                                                | 0                                  |
| wrapper probes: /tmp copy + fake vpnc-script, /bin/sh and /bin/dash (tables above)                                     | 0                                  |
| git grep 1 MiB / 1_048_576 (stale cap text)                                                                            | 0 (only import XML cap, unrelated) |
