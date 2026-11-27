# 025 review, round 1, security pass

verdict: FAIL
mode: security
pass_sha: 37b92c3a1b3181fef8ade7586357ab413c01fdd8

Scope: the security surface only (reviewer-rare _Security pass_): packaging/vpnc-wrapper.sh, the
Helper's routing decode and child env (`apply_tunnel_env`, `RoutingEnv`), argv `--script=`,
`verify()` of the wrapper, packaging/helper-install.sh install/uninstall; checks h, i, k. Checks
a–g and 4.1–4.2 are the normal reviewer's. Full gate not run, by policy; `run: quick`, so no
test-related.

## 4.0 (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

Tests: not run by this pass. The targeted run of `helper` tests `vpnc_wrapper`, `hostile`,
`install_script` was refused by the session's permission classifier; the normal reviewer runs
4.1. Evidence here is the direct probes below, run against packaging/vpnc-wrapper.sh as built.

## Findings

### 1. [wording] vpnc-wrapper header claims every `OCUI_*` variable is unset before vpnc-script runs

- packaging/vpnc-wrapper.sh:12-14. The header says no other variable is changed "except the
  CISCO_SPLIT_INC* / CISCO_IPV6_SPLIT_INC* entries below and the OCUI_* variables (unset before
  vpnc-script runs)". Code (lines 321-326) unsets only `OCUI_ROUTING_MODE` and
  `OCUI_INCLUDE_<n>` / `OCUI_EXTRA_<n>` for n = 0..64; any other `OCUI_*` name passes through
  to vpnc-script unread (by design: T24 asserts `OCUI_SCRIPT` passes through). The code is right;
  the comment is a claim over an open set (`OCUI_*`) that a probe breaks (general.md _Claims and
  guards_, check i).
- Reproduced: `env -i OCUI_ROUTING_MODE=only OCUI_INCLUDE_0=10.0.0.0/8 OCUI_INCLUDE_65=0.0.0.0/0 /bin/sh -c <dir>/x.vpnc-wrapper`
  with a fake vpnc-script that dumps env: it sees `OCUI_INCLUDE_65=0.0.0.0/0` (sh, dash, zsh).
- Fixed: packaging/vpnc-wrapper.sh:12-14, old →
  `# INTERNAL_IP6_NETMASK, and its own $0. No other variable is read or changed, except the`
  `# CISCO_SPLIT_INC* / CISCO_IPV6_SPLIT_INC* entries below and the OCUI_* variables (unset before`
  `# vpnc-script runs). PATH and IFS are set here first.`
  new →
  `# INTERNAL_IP6_NETMASK, and its own $0. No other variable is read or changed, except the`
  `# CISCO_SPLIT_INC* / CISCO_IPV6_SPLIT_INC* entries below and OCUI_ROUTING_MODE, OCUI_INCLUDE_<n>`
  `# and OCUI_EXTRA_<n> for n = 0..64 (unset before vpnc-script runs; any other OCUI_* name passes`
  `# through unread). PATH and IFS are set here first.`
- Class: open-set claim in a root-run script's contract comment.

| shape                            | result                                         |
| -------------------------------- | ---------------------------------------------- |
| `OCUI_ROUTING_MODE`              | unset (matches claim)                          |
| `OCUI_INCLUDE_0`, `OCUI_EXTRA_0` | unset (matches claim)                          |
| `OCUI_INCLUDE_65=0.0.0.0/0`      | passed through to vpnc-script (claim false)    |
| `OCUI_EXTRA_99=1.0.0.0/8`        | passed through (claim false)                   |
| `OCUI_SCRIPT`, `OCUI_FOO`        | passed through (claim false; T24 asserts this) |

## Probes (this pass)

Harness: a copy of packaging/vpnc-wrapper.sh as `<tmp>/x.vpnc-wrapper` beside a fake
`x.vpnc-script` that records env and argv; run with `env -i` under `/bin/sh -c` (bash, the
host's /private/var/select/sh), `/bin/dash` and `/bin/zsh --emulate sh` (the third shell macOS
lets an admin select for /bin/sh; not in the implementer's tests).

| probe                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | result                                                                                                               |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| baseline only + IPv6 extra + server split 2, three shells                                                                                                                                                                                                                                                                                                                                                                                                                                 | identical exact `CISCO_SPLIT_INC*` / `CISCO_IPV6_SPLIT_INC*` set; server's entries 0..1 replaced; args forwarded     |
| 39 hostile include values × 3 shells: `$(touch …)` suffix, space-joined pair, `/*`, `*/8`, `0x0a…`, `/+8`, `/ 8`, leading/trailing space, tab, `1e1…`, bash arithmetic-subscript injection `a[$(touch …)]` in address and prefix, `/x`, `/-8`, `10.00…`, `10..0.0`, `.10…`, `10.0.0.0./8`, `/0x20`, 9 and 7 IPv6 groups, `000g`, `/032`, `::ffff:10.0.0.0/104` expanded, `fec0::/10`, `ff…ff/128`, trailing `\`, `11.0.0.0/7`, `128.0.0.0/1`, `0.0.0.0/32`, `127.0.0.1/32`, `240.0.0.0/4` | all exit 3 + `refused OCUI_INCLUDE_0`, vpnc-script not run, no PWN file                                              |
| accepted edge values (`10.0.0.0/32`, `10.0.0.0/9`, `255.255.255.255/32`, `223.255.255.0/24`, `64:ff9b::/96`)                                                                                                                                                                                                                                                                                                                                                                              | accepted, exact entries                                                                                              |
| parity with Rust `Cidr` accepted set (fd00::/16, fec0::/16, 2fff:…:ffff/128, 2001:db8::1/128, 100.64.0.0/10, 240.0.0.0/8, 8.8.8.8/32, 1::/16, fe00::/16) sh + dash                                                                                                                                                                                                                                                                                                                        | all accepted                                                                                                         |
| env `IFS=0123456789./`, `script=/tmp/evil`, `seen=10.0.0.0/8`, `v4=…`, `ENV=`, `BASH_ENV=` pointing at a touch script, `SHELLOPTS=xtrace` × 3 shells                                                                                                                                                                                                                                                                                                                                      | correct routing output; no ENV/BASH_ENV file ran; `script` override ignored (unreachable anyway: Helper `env_clear`) |
| server `CISCO_SPLIT_INC=9999` in only mode                                                                                                                                                                                                                                                                                                                                                                                                                                                | completes, count 1                                                                                                   |
| server `CISCO_SPLIT_INC=1` with stale `_1_ADDR` beyond count                                                                                                                                                                                                                                                                                                                                                                                                                              | count rewritten to 1; stale entry beyond count left (vpnc-script reads only `< count`)                               |
| server `CISCO_SPLIT_INC=-1`, `1e3`                                                                                                                                                                                                                                                                                                                                                                                                                                                        | exit 3 refused, not run                                                                                              |
| `CISCO_IPV6_SPLIT_INC=2` + `INTERNAL_IP6_NETMASK` only, only mode with IPv4 include                                                                                                                                                                                                                                                                                                                                                                                                       | `CISCO_IPV6_SPLIT_INC=0` (no IPv6 default route)                                                                     |
| `OCUI_INCLUDE_65`, `OCUI_EXTRA_99`                                                                                                                                                                                                                                                                                                                                                                                                                                                        | ignored for routing; passed through unread (Finding 1)                                                               |

Read, not re-run (normal reviewer's 4.1): T15 `refused_wrapper_shapes_run_nothing` + Guard 2
table (symlink, 0775, 0757, ACL, dir, missing), T18 `connect_with_bad_routing_is_malformed_and_spawns_nothing`
(Connect password/cookie + ProbeFingerprint × routing shapes → Malformed, nothing spawned),
T16 `tunnel_env_is_fixed_plus_routing` (`env_clear` drops a pre-set `OCUI_SCRIPT`, `PATH`),
T12 argv `--script=` constant over 336 cases, T13 `${0%vpnc-wrapper}vpnc-script` == `VPNC_SCRIPT`,
T28/T29 install/uninstall of the wrapper and refusal of a symlinked/missing/dir source.

## Check h

- `make security`: exit 2, only `gitleaks (commits)` failed. The one leak is
  `tests/it/ocserv/it-user.env` in commit a4466e6, which is on `origin/task/016-…` only (not in
  HEAD's history, not on origin/dev); gitleaks scans every local ref. Branch range
  `origin/dev..HEAD` (10 commits): no leaks; working tree: no leaks; cargo audit, cargo deny
  (advisories, bans, licenses, sources ok), osv-scanner and semgrep clean. Not a finding for 025.
- Secrets: routes are not secrets; no new secret, argv token or log line carries one. Wrapper
  stderr names a variable, never a value. `Debug` of `Cidr`/`Routing`/`RoutingInput` prints
  counts only.
- Injection: no `eval`; `set -f`; values pattern-checked before any arithmetic; `exec` with the
  quoted sibling path only; `--script=` a compile-time constant.

## Notes (non-blocking)

- accept: `$0` allows `..` segments (`/a/../b/x.vpnc-wrapper`). Only a root caller sets `$0`
  (openconnect, from the constant `--script=`); a non-root caller gains nothing. Flag: guard.
- accept: helper-install.sh checks only the final component of `packaging/vpnc-wrapper.sh` for a
  symlink; the source is the installing admin's own checkout, the same trust as the Helper binary
  it builds. Flag: guard.
- accept: the wrapper's internal lowercase names (`script`, `seen`, `v4`, …) would be exported
  to vpnc-script if present in the incoming env; unreachable (Helper `env_clear`, openconnect's
  names are uppercase). The "no other variable is changed" sentence is strictly about the app's
  and openconnect's names.
- defer (task 016 owner): `make security` fails on any checkout that has fetched
  `origin/task/016-…` because `gitleaks git` scans all refs; allow-list or move the IT password.

## Commands run

| command                                                                                           | exit                                        |
| ------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| git fetch origin; git status; git rev-parse HEAD                                                  | 0                                           |
| git diff origin/dev...HEAD (stat, per-path)                                                       | 0                                           |
| node scripts/test-evidence.mjs check --app app --task-doc …                                       | 0                                           |
| /tmp/rev025sec/harness.sh (baseline × sh, dash, zsh)                                              | 0                                           |
| /tmp/rev025sec/hostile.sh (39 values × 3 shells)                                                  | 0                                           |
| parity probe (10 values × sh, dash)                                                               | 0                                           |
| bash /tmp/rev025sec/envprobe.sh (14 env shapes × 3 shells)                                        | 0                                           |
| make x CMD="cargo nextest run -p helper --test vpnc_wrapper --test hostile --test install_script" | denied (permission classifier)              |
| make security                                                                                     | 2 (gitleaks commits: other branch's commit) |
| gitleaks git --log-opts=origin/dev..HEAD .                                                        | 0                                           |
| bash scripts/app-security.sh worktree                                                             | 0                                           |
| node scripts/claims-scan.mjs                                                                      | 0                                           |
