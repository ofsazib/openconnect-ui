# 032 — review round 1, security pass

verdict: FAIL
mode: security
pass_sha: 0b99800

Scope: security surface only (reviewer-rare _Security pass_): steps 1–2, 4b probes, checks h, i, k
on the pf rules, the state file, the Helper command set, the spawned programs and the uninstall
script. Checks a–g and 4.1–4.2 are left to the normal review. Full gate not run, by policy.

## 4.0 (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

4.1/4.2 skipped (security pass). Probe-evidence run of the kill-switch, hostile and uninstall tests:
112 run, 111 passed, 1 failed (`hostile::other_uid_cookie_connect_is_peer_rejected`, BrokenPipe in
`tests/common/mod.rs:260`); rerun alone once: pass (see notes).

`make security`: exit 0 ("security: all scanners passed").

## Findings (most severe first)

### F1 — LAN allow-list passes public ranges (`allow_lan`, TunnelCrack "LocalNet" class)

- Where: `crates/core/src/killswitch/addr.rs:149-177` (`LanNet::from_iface`): the only checks are
  prefix length (v4 8..=32, v6 16..=128), contiguous mask and not multicast. Any address class passes.
- What: with `allow_lan`, a hostile or misconfigured network (the hotel Wi-Fi the kill switch is for)
  hands out e.g. `8.8.4.4` with netmask `255.0.0.0` by DHCP; the Helper builds
  `pass out quick inet from any to 8.0.0.0/8 keep state` and the system routes that /8 on-link
  (more specific than the Tunnel's default), so traffic to it leaves outside the Tunnel. This is the
  published LocalNet attack (TunnelCrack, 2023). The user-facing label promises "devices on the local
  network" only.
- Reproduced: temp probe test (deleted) calling `lan_set` + `rules::build`:

  | shape (iface addr / mask)             | result                                    |
  | ------------------------------------- | ----------------------------------------- |
  | 8.8.4.4 / 255.0.0.0                   | `pass out … to 8.0.0.0/8`                 |
  | 17.1.2.3 / 255.0.0.0                  | `pass out … to 17.0.0.0/8`                |
  | 1.1.1.2 / 255.255.255.0               | `pass out … to 1.1.1.0/24`                |
  | 2001:4860::5 / ffff::                 | `pass out … to 2001::/16`                 |
  | 2a00:1450::1 / ffff:ffff::            | `pass out … to 2a00:1450::/32`            |
  | ::ffff:1.2.3.4 / ffff::               | `pass out … to ::/16`                     |
  | 192.168.1.5 / 255.255.255.0 (control) | `pass out … to 192.168.1.0/24` (expected) |

- Fixed looks like: `LanNet::from_iface` refuses a network not contained in a closed list of
  local ranges (v4: 10/8, 172.16/12, 192.168/16, 169.254/16; v6: fe80::/10, fc00::/7; extend only by
  decision), final arm `Err`; T4 gains every row above as refused; the task doc's §2/§8b state the
  range rule (a public-address LAN then needs the switch off: a Known limit, human decision).
- Class: a fail-closed guard's allow-list entry too wide (bounds the size, not the address class).
- needs permanent test (rows above as refusal rows in `addr::tests::lan_net_allow_list`).

### F2 — DHCP / DHCPv6 pass rules pass UDP to any internet host from any user process

- Where: `crates/core/src/killswitch/rules.rs:93-94, 103-104`: `pass quick inet proto udp from any
port 68 to any port 67`, `… port 67 to any port 68`, `pass quick inet6 proto udp from any port 546
to any port 547`, `… 547 to any port 546` — no direction, no interface, destination `any`; also in
  the Safe rules.
- What: macOS lets an unprivileged process bind ports below 1024 (since 10.14). Any user process
  can send UDP from port 68 to any address on port 67 (or 67 → any:68, 546 → any:547), outside the
  Tunnel, kill switch on or tampered-safe. Not in the task's Known limits (19 and 20 list the other
  widenings; this one is not listed), so the objective "nothing leaves the Mac outside the Tunnel"
  is broken without a recorded decision.
- Reproduced: as uid 501, `bind(0.0.0.0:67)` OK, `bind(0.0.0.0:68)` OK, `bind([::]:546)` OK
  (547 in use on this host); the rule text above (probe printed from `build(&RuleInput::Safe)`).

  | shape                        | result                                                  |
  | ---------------------------- | ------------------------------------------------------- |
  | user bind :68 → any:67       | bindable; rule passes any destination                   |
  | user bind :67 → any:68       | bindable; rule passes any destination (both directions) |
  | user bind [::]:546 → any:547 | bindable; rule passes any destination                   |
  | :547 → any:546               | rule passes any destination (port held by system here)  |
  | Safe rules (tampered file)   | same four lines present                                 |

- Fixed looks like: either narrow the rules (DHCPv6: `from fe80::/10 port 546 to ff02::1:2 port
547` out and `from fe80::/10 port 547 to fe80::/10 port 546` in; DHCPv4 server→client `in` only,
  client→server to `255.255.255.255` plus the LAN subnets) with T1 golden rows, or record it as a
  Known limit with a human decision (like 19) in the task doc and plan.
- Class: the same allow-list-too-wide class as F1 (a pass by port alone).
- needs permanent test (golden rows asserting no DHCP line has destination `any`, if narrowed).

### F3 — Uninstall never releases the Helper's pf token on a real Mac (boot id case)

- Where: `packaging/helper-install.sh:420-434` (`release_kill_switch`): `boot` is taken from the state
  file by a lower-case-only regex (the Helper writes `BootId` lower-cased, `state.rs:31-40`), and
  `now=$("$SYSCTL" -n kern.bootsessionuuid)` is compared raw with `[ "$now" = "$boot" ]`. macOS prints
  the UUID upper-case (this host: `33112ABE-E51D-45B0-A123-FC44B71C7F29`), so the comparison is always
  false: `stale_token`, no `pfctl -X`. The pf enable reference leaks until reboot (§2 "release a
  same-boot token" not met; the header comment at :17-18 claims it is).
  T30's stub prints a lower-case `BOOT`, so the test passes only with a shape macOS never produces.
- Reproduced: ran the script with `--prefix`, stub pfctl/launchctl, a state file with
  `boot_id = "<lower-case current id>"`, and a sysctl stub printing the real output: log has only
  `pfctl -a … -F rules`, stderr `stale_token`, no `-X`.

  | sysctl output           | file boot_id                                      | result                     |
  | ----------------------- | ------------------------------------------------- | -------------------------- |
  | upper-case (real macOS) | lower-case (Helper writes)                        | no `-X`, stale_token (bug) |
  | lower-case              | lower-case                                        | `-X` (T30 row)             |
  | upper-case              | upper-case (not written by Helper; regex refuses) | no `-X`                    |
  | empty                   | lower-case                                        | no `-X` (correct)          |
  | other boot              | lower-case                                        | no `-X` (correct)          |

- Fixed looks like: lower-case `now` before comparing (e.g. `now=$(… | tr 'A-F' 'a-f')`) and
  validate it against the UUID regex; T30's sysctl stub prints an upper-case id in the release row.
- Class: comparing a canonicalised stored value with an uncanonicalised live value.
- needs permanent test (T30 row with upper-case sysctl output).

## Probes (new or differing from the impl log)

| probe                                                                                              | result                                                       |
| -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| LAN public ranges (F1 table)                                                                       | pass out to public /8, /16, /24 — FAIL                       |
| user-bind DHCP ports 67/68/546                                                                     | bindable as uid 501 — F2                                     |
| uninstall with real-case sysctl output                                                             | no release — F3                                              |
| `make security`                                                                                    | exit 0                                                       |
| kill_switch_off_refusals, other-uid rows, each_tampered_file_fails_closed, restart_* , uninstall_* | pass                                                         |
| new log lines (grep of added `tracing::`)                                                          | ids, kinds, counts, status only; no address, host or token   |
| `--resolve` argv                                                                                   | host + typed IP only; no secret                              |
| pfctl/sysctl spawn                                                                                 | absolute program, `env_clear`, argv from closed enum / const |
| state file open                                                                                    | `O_NOFOLLOW                                                  | O_NONBLOCK`, fstat owner/mode/nlink/size; dir lstat 0700 check |

## Notes (non-blocking)

- defer (task: kill-switch hardening follow-up): if the `ocui-killswitch` thread fails to spawn,
  `restore()` returns at once (`killswitch.rs` `restore`: the send fails), the status stays
  `Inactive` though a state file says active — the menu shows no `Degraded` line. Rare; flag: a
  fail-closed reporting gap.
- accept (flag: lock/order): `KillSwitchOff` queued after an in-flight `Arm` lets that Connect spawn
  with the rules cleared — matches P1 "the later command wins".
- defer (known-failures): `hostile::other_uid_cookie_connect_is_peer_rejected` failed once with
  BrokenPipe in the test helper's `send` (Helper closes on peer reject before the client finished
  writing; the Connect frame grew in this task); passed on the single rerun.

## Commands run

| command                                                                                             | exit    |
| --------------------------------------------------------------------------------------------------- | ------- |
| `git fetch origin`                                                                                  | 0       |
| `git diff origin/dev...HEAD` (stat, per-path)                                                       | 0       |
| `/usr/sbin/sysctl -n kern.bootsessionuuid`                                                          | 0       |
| uninstall probe (`bash packaging/helper-install.sh uninstall --prefix <tmp>` with stubs)            | 0       |
| `python3 -I` bind probes on 67/68/546/547 as uid 501                                                | 0       |
| `make security`                                                                                     | 0       |
| `make x CMD="cargo nextest run -p ocui-core -p helper -E '…killswitch                               | hostile | uninstall…'"` | 2 (1 flake) |
| `make x CMD="cargo nextest run -p helper --test hostile other_uid_cookie_connect_is_peer_rejected"` | 0       |
| `make x CMD="cargo test -p ocui-core --test zz_probe_032_rev"` (temp probe, deleted)                | 0       |
| `node scripts/claims-scan.mjs`                                                                      | 0       |
| `node scripts/test-evidence.mjs check --app app --task-doc …`                                       | 0       |
