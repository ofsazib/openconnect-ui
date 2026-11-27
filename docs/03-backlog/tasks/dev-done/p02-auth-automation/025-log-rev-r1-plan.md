verdict: FAIL
mode: plan
pass_sha: 659515ffa2e4a655d44bc1f038b295ccabc871d1

# 025 — plan review, round 1

Scope: the task doc, `025-log-plan.md` (commit 659515f), spec §F13 / FR-NET-001,
`general.md` → _Claims and guards_, `app.md` → _Privileged helper and IPC_, and Homebrew's
installed `vpnc-script` (`/opt/homebrew/etc/vpnc/vpnc-script`, the file 005 pins, read to check
the D8 and Known-limit claims). No source, tests, make targets or probes (plan mode). Full gate
not run, by policy; 4.0 / test-related not applicable in plan mode.

## Checklist

| item                              | result                                                                                                                           |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | pass, except the D9 env-reading mechanism (F1)                                                                                   |
| 2 Kinds                           | FAIL: F1 (unset vs set-empty env value), F2 (`only` + gateway IPv6 + no IPv6 entry), F3 (hidden `include` rows in `server` mode) |
| 3 Locks                           | N/A — no lock added or changed (plan _Self-review_ 3 holds)                                                                      |
| 4 AC → test row                   | FAIL: F2, F3 have no row; every other AC / §8 / §8b / §9b / §13 line has one                                                     |
| 5 Known limits                    | pass (KL 4 checked against vpnc-script lines 1029–1040: no DNS /32 routes in split mode, so KL 4 holds)                          |
| 6 Siblings                        | pass                                                                                                                             |
| 7 Doc fixes                       | FAIL: F4 (task-doc sites missing)                                                                                                |
| 8 Outbound order                  | pass                                                                                                                             |
| 9 Known traps                     | FAIL: F5 (internal contradiction on `/0`)                                                                                        |

Self-review rows 2, 4 and 7 were marked pass and are not (F1–F4).

## Findings

### F1 — D9 env read exits on every normal run under `set -eu`; presence rule undefined (blocking)

`025-log-plan.md:22` (D9). `v=$(/usr/bin/printenv "$n"; echo x)` runs under `set -e`. POSIX `sh`
(dash, and bash as `/bin/sh` in POSIX mode) keeps `-e` in a command-substitution subshell, so for
an **unset** index (every index past the list's end, every run) `printenv` exits 1, the
substitution's status is 1, and the assignment kills the wrapper: exit 1 (not D18's 3, no stderr
line) and vpnc-script never runs. Fail-closed, but every connection fails. Separately, the plan
never says how "present" is decided, so a **set-but-empty** value (`OCUI_INCLUDE_0=`) has no
listed outcome (item 2).
Fixed looks like: D9 reads presence from `printenv`'s exit status in an `if` (0 → present, read
the value with the `; echo x` form; 1 → absent; any other → refuse `<NAME>`); a present empty
value → refuse (lists and `OCUI_ROUTING_MODE`); T23 gains rows `OCUI_INCLUDE_0=` (empty),
`OCUI_EXTRA_0=` (empty), `OCUI_ROUTING_MODE=` (already listed) and T20/T21 already prove the
absent-index path once T26 runs them under both shells.
Class: the wrapper's input classification of env names.

| shape                                 | outcome under the plan as written       |
| ------------------------------------- | --------------------------------------- |
| index past the list end (unset)       | wrapper dies with exit 1 under `set -e` |
| `OCUI_EXTRA_0` unset, `server` mode   | dies (same)                             |
| `OCUI_INCLUDE_0=` set empty           | unlisted                                |
| `OCUI_EXTRA_3=` empty after `_0`–`_2` | unlisted (gap or bad value?)            |
| `printenv` exit status other than 0/1 | unlisted                                |

### F2 — `only` mode with gateway IPv6 and no IPv6 entry: no test row (blocking)

D8 (`:21`) and T22 (`:162`). vpnc-script (lines 1045–1059) sets an IPv6 **default route** through
the Tunnel when `CISCO_IPV6_SPLIT_INC` is empty and `INTERNAL_IP6_ADDRESS`/`_NETMASK` is set. So
in `only` mode with only IPv4 entries on an IPv6-capable gateway, the wrapper must export
`CISCO_IPV6_SPLIT_INC=0` (and unset the server's entries), or all IPv6 traffic goes through the
VPN, against the meaning of `only`. D8's text implies `0` but T22 tests only the IPv4 mirror
(`CISCO_SPLIT_INC=0`). Fixed: D8 states "`only` + gateway IPv6 → `CISCO_IPV6_SPLIT_INC` = the
IPv6 entry count, `0` when none"; T22 gains rows: `only` + IPv4-only includes + `INTERNAL_IP6_ADDRESS`
set (and the server's `CISCO_IPV6_SPLIT_INC=2` + entries) → `CISCO_IPV6_SPLIT_INC=0`, no
`CISCO_IPV6_SPLIT_INC_0_*`; the same with only `INTERNAL_IP6_NETMASK` set.

| shape                                                             | covered?                       |
| ----------------------------------------------------------------- | ------------------------------ |
| only, IPv6 includes, no IPv4, gateway IPv4                        | yes (T22, `CISCO_SPLIT_INC=0`) |
| only, IPv4 includes, gateway IPv6 via `INTERNAL_IP6_ADDRESS`      | no                             |
| only, IPv4 includes, gateway IPv6 via `INTERNAL_IP6_NETMASK` only | no                             |
| only, server pushed `CISCO_IPV6_SPLIT_INC` entries, no user IPv6  | no                             |
| server mode, gateway IPv6 full tunnel + IPv6 extra                | yes (D8 / KL 5)                |

### F3 — Settings: hidden `include` rows in `server` mode have no defined validation or row (blocking)

D2 (`:15`), D17 (`:30`), T30 (`:169`). Settings keeps typed `include` rows while the mode is
`server` (the editor is hidden), and `validate` "adds the routing checks (D2, D3)". Undefined: an
invalid or duplicate-of-`extra` row in the hidden `include` list — does it block Save with an
error on a field the user cannot see? Fixed: the plan states `validate` skips `include` (its
entries and the cross-list duplicate check) in `server` mode, and T30 gains rows: `server` mode
with a hidden invalid `include` row → Save allowed, `Job::Save` input `include == []`; hidden
`include` row equal to an `extra` row → no `Duplicate`; switch back to `only` → the row and its
error show again.

| shape                                             | defined?              |
| ------------------------------------------------- | --------------------- |
| server + hidden valid include rows                | yes (written as `[]`) |
| server + hidden invalid include row               | no                    |
| server + hidden include == an extra row           | no                    |
| server + hidden empty include row                 | no                    |
| only → server → only round trip of an invalid row | no                    |

### F4 — [wording] task-doc sites the plan's behaviour makes false, missing from _Doc fixes_

Add these rows to the plan's _Doc fixes_ (task doc
`docs/03-backlog/tasks/p02-auth-automation/025-per-profile-split-tunnel-and-extra-routes-through-the-apps-own-vpnc-script-wrapper.md`):

- `:38-42` (§2 wrapper bullet) old: `It reads only \`OCUI_ROUTING_MODE\`, \`OCUI_INCLUDE_<n>\`, \`OCUI_EXTRA_<n>\`, re-validates each value with a strict shell pattern (digits, \`.\`, \`:\`, hex, \`/\` only), sets \`CISCO_SPLIT_INC\`/\`CISCO_SPLIT_INC_<n>_ADDR/MASK/MASKLEN\` (and the IPv6 equivalents) for \`only\` mode, appends \`extra\` entries, then \`exec\`s the pinned vpnc-script with the same arguments.`→ new:`Of the app's variables it reads only \`OCUI_ROUTING_MODE\`, \`OCUI_INCLUDE_<n>\`, \`OCUI_EXTRA_<n>\` (plus openconnect's \`CISCO_SPLIT_INC\`, \`CISCO_IPV6_SPLIT_INC\`, \`INTERNAL_IP6_ADDRESS\` and \`INTERNAL_IP6_NETMASK\`, and its own \`$0\`), re-validates each value with case patterns and arithmetic (digits, \`.\`, \`:\`, lowercase hex, \`/\` only; IPv6 as 8 four-digit groups), sets \`CISCO_SPLIT_INC\`/\`CISCO_SPLIT_INC_<n>_ADDR/MASK/MASKLEN\` (and the IPv6 equivalents, only when the gateway assigned IPv6) for \`only\` mode, appends \`extra\` entries to a server split list (on a full tunnel nothing is added), then \`exec\`s the pinned vpnc-script beside it with the same arguments.`
- `:32` (§2 CIDR rule) old: `IPv4 or IPv6 network in canonical form (host bits zero)` → new: `IPv4 or IPv6 network in canonical form (host bits zero; the text equals Rust std's own display of the parsed address, so no leading zeros and lowercase compressed IPv6)`
- `:96` (§8) old: `- \`server\` mode with \`extra\` entries → server routes plus extras.`→ new:`- \`server\` mode with \`extra\` entries → the server's split routes plus the extras; on a full tunnel (no server split list) nothing is added (Known limit 5).`
- `:111-113` (§8b Guard 2) old: `the wrapper ignores every name not in its list and uses an absolute path for vpnc-script.` → new: `the wrapper reads no \`OCUI_*\` name outside its list, resets \`PATH\` and \`IFS\`, and runs only the vpnc-script beside its own absolute \`$0\` (refused otherwise).`
- `:97-101` (§8 Known limits) old `items 1–3` → new: items 1–3 as they are, then plan Known limits 4–14 copied verbatim (`025-log-plan.md:235-254`), renumbered 4–14.

Code is unaffected (plan only).

### F5 — [wording] plan contradicts itself on `/0`

`025-log-plan.md:41`: the prefix rule `[1-9][0-9]*` makes `0.0.0.0/0` and `::/0` `BadFormat`,
while D4 (`:17`) and T2 (`:142`) say `OutOfRange`. Replace on `:41-42`
old: ``prefix `[1-9][0-9]*` (≤ 3 digits) else `BadFormat`;``
new: ``prefix `0` or `[1-9][0-9]{0,2}` else `BadFormat`;``

## Rulings on D1–D18 (non-blocking)

- D1, D3, D5, D6, D10, D12, D13, D14, D17, D18: accept as built.
- D2: accept, with F3.
- D4: accept (overlap, closed list; KL 9 states the accepted ranges). Note: T9's "8 full groups"
  IPv6 values must avoid `ff00::/8`, `fe80::/10` and `::/16` (e.g. `2fff:…`), or T9 fails on
  `Reserved`, not on size.
- D7: accept. openconnect runs `/bin/sh -c <--script value>`, so `$0` is the pinned path; the
  `$0` rule plus root-only invocation makes the sibling the verified vpnc-script.
- D8: accept, with F2. Checked against vpnc-script: `CISCO_SPLIT_INC=0` gives no IPv4 default
  route; disconnect deletes the same entries, so running the same transform every `reason` is right.
- D9: FAIL as written (F1).
- D11: accept (precedent 013/014/018; KL 14 states it). Flag: an old Agent sees `Malformed`, not a
  version error.
- D15: accept: deviates from the locked spec's per-Profile script path (FR-NET-001), so an ADR fits.
- D16: accept (T9 asserts; build stops if over). Note: 96 % of the cap; the next Profile field
  will need the cap revisited.
- Proposed task-doc fixes (child env = PATH + STDBUF1 + LC_ALL + OCUI_*, §2 refused-range list
  → D4, KL 4–14): accept, plus F4's rows.

## Commands run

| command                                       | exit |
| --------------------------------------------- | ---- |
| `git fetch origin`                            | 0    |
| `git rev-parse HEAD`                          | 0    |
| `git log -1 --format=%H -- …/025-log-plan.md` | 0    |
| `git status --short`                          | 0    |
