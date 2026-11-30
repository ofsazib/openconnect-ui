verdict: FAIL
mode: plan
pass_sha: a2a1a2c7584d1b94b37e358bf6c2b31de05a98cf

# 032 — plan review, round 1

Read: task doc (full), `032-log-plan.md` (commit a2a1a2c), spec §F16 + Non-functional (Security),
register FR-NET-003 and gap 10, `general.md` → _Claims and guards_ / _Guards_. To check the plan's
sibling claims (checklist item 6) I also grepped the Agent's `Disconnect` senders and read the
task docs for 029 and 023. No code, tests, `make` targets or probes were run (plan mode, run: quick).

## Checklist

| item                            | result                                                                                                                                                           |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model / refusal shapes | pass: G1–G4 each have a threat line, an invariant, an allow-list and a default branch that refuses                                                               |
| 2 Kinds                         | FAIL: F2 (the traffic kinds the block rule must classify lack IPv6 NDP / DHCPv6 / the DTLS port), F3 (the D4 reuse key)                                          |
| 3 Locks                         | pass: one worker thread and FIFO order from the one actor; no lock                                                                                               |
| 4 AC → test rows                | FAIL in part: no row or outcome for a failed restore (F4); everything else is mapped                                                                             |
| 5 Known limits                  | FAIL: F7 (wording; limits stated nowhere)                                                                                                                        |
| 6 Siblings                      | FAIL: F1 (uninstall order races the running Helper), F5 (029 shares the state dir, mode 0700 vs 0755), F6 (stop actions that don't clear; 023's auto-Disconnect) |
| 7 Doc fixes                     | FAIL: F8 (wording; six task-doc sites without a row). The self-review marked 7 pass                                                                              |
| 8 Outbound order / deadlines    | FAIL: F4 (restore errors have no outcome); F9 (a token from a previous boot gets released). Self-review marked 8 pass                                            |
| 9 Stale text                    | pass                                                                                                                                                             |

## Rulings on D1–D22

| #   | ruling                                                                                                                                 |
| --- | -------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | Approved (state first, then load). Known limit 9 covers the crash between `-E` and the write                                           |
| D2  | Approved                                                                                                                               |
| D3  | Approved, with QA on the IPv6 form (Known limit 12). See F2: with an IPv6 first address the pass rule is useless without NDP           |
| D4  | Approved with a change (F3): reuse only when the stored record matches the request's host, port and `allow_lan`, not just `profile_id` |
| D5  | Approved                                                                                                                               |
| D6  | Approved; add the siblings in F6                                                                                                       |
| D7  | Approved                                                                                                                               |
| D8  | Approved; QA (Known limit 12)                                                                                                          |
| D9  | Approved                                                                                                                               |
| D10 | Approved                                                                                                                               |
| D11 | Approved; add `host` if F3 picks that option                                                                                           |
| D12 | Approved; needs a doc-fix row on §8b Guard 2 (F8)                                                                                      |
| D13 | Approved                                                                                                                               |
| D14 | Approved                                                                                                                               |
| D15 | Approved; needs a doc-fix row on §2 (F8)                                                                                               |
| D16 | Approved; needs a doc-fix row on §2 (F8)                                                                                               |
| D17 | Approved                                                                                                                               |
| D18 | Approved (skipping only the refused net is better than §8b's text); needs a doc-fix row on §8b (F8)                                    |
| D19 | Approved                                                                                                                               |
| D20 | Approved (same as 025/026: Agent and Helper ship from one build)                                                                       |
| D21 | Rejected as built (F1): run the bootout first, then flush/release/delete, and release only a token from the same boot (F9)             |
| D22 | Approved; add the known limit for an arm that finishes after `ARM_WAIT` (F7)                                                           |

## Findings (most severe first)

### F1 — D21: uninstall flushes the anchor before stopping the Helper, so a running Helper can put the rules back

- Where: plan D21; Packaging bullet (`release_kill_switch` before `unload`); T30.
- What: `do_uninstall` flushes the anchor and deletes the state file while the Helper is still
  running. Then the bootout sends SIGTERM, and the Helper keeps its rules on SIGTERM (T26). In that
  window the Helper can still take a 010 reconnect `Connect` (Arm → `-E`, write state, `-f -`), a
  014 `Kick` (Reload → `-f -`) or a queued job, and load the anchor again. The Helper is then gone
  and so is its escape hatch (`KillSwitchOff` has nobody to answer it). Traffic stays blocked
  until reboot, and the `killswitch.toml` it rewrote stays on disk too (this breaks AC8).
- Fixed looks like: bootout/unload first; once the Helper has exited, run `pfctl -a <anchor> -F
rules`, `-X <token>` (F9 rule), remove the state file and rmdir. T30 asserts that the stub pfctl
  `-F` comes **after** `launchctl bootout` in the recorded order. Prefer `/sbin/pfctl` with a
  `PFCTL` override for the test over a PATH lookup (that matches the pinned-program rule; this
  part is a note).
- Class: teardown that runs while the actor that re-creates the resource is still alive.

| shape                                       | result                                                                                                    |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| 010 reconnect Arm between flush and bootout | re-loads the anchor and rewrites the state file (plan as written)                                         |
| 014 Kick → Reload in the window             | re-loads the anchor                                                                                       |
| Arm job already queued on the worker        | runs after the flush                                                                                      |
| Helper SIGTERM handling                     | no `-F` (T26), so nothing removes the rules again                                                         |
| 029 `Remove Helper` (same effect, future)   | same race unless the Agent cancels reconnects and sends `KillSwitchOff` last, right before `unregister()` |

### F2 — The block rule's closed list has no IPv6 neighbour discovery, no DHCPv6 and no DTLS port

- Where: `rules.rs` templates 1–6; D3; D19; T1.
- What: `block drop quick all` drops ICMPv6. Without ICMPv6 types 133–136 (router/neighbour
  solicitation and advertisement) the Mac can't resolve its IPv6 router's link-layer address. So
  the `inet6` gateway pass rule (template 3) carries no packets once the neighbour cache entry
  ages out. That matters because getaddrinfo usually returns IPv6 first on a dual-stack network,
  and D3 passes the **first** gateway address to `--resolve`: with no fallback the reconnect
  fails. Template 4 is IPv4 DHCP only (no DHCPv6 546/547, no RA), so on IPv6/SLAAC networks
  address configuration also stops. Third: the gateway rule passes only the HTTPS port, but the
  server picks the DTLS port (`X-DTLS-Port`, e.g. ocserv `udp-port`) and it can differ. DTLS is
  then blocked silently and openconnect falls back to TLS.
- Fixed looks like: either (a) add closed templates `pass quick inet6 proto icmp6 icmp6-type {
routersol routeradv neighbrsol neighbradv } keep state` (link-scope only:
  `from fe80::/10` / `to { fe80::/10 ff02::/16 }`) and, if wanted, DHCPv6. Or (b) make D3 prefer an
  IPv4 gateway address for `--resolve` when one exists, and state "IPv6-only gateways fail
  closed" as a known limit. Plus a known limit for the DTLS port (or a pass for the server's DTLS
  port once it is known). T1 golden rows for the chosen option; T31 row for an address set with
  IPv6 first.
- Class: a fail-closed rule list that is missing a traffic kind the allowed path depends on.

| shape                                                                       | result                                            |
| --------------------------------------------------------------------------- | ------------------------------------------------- |
| IPv6-first dual-stack gateway, reconnect after the neighbour cache ages out | blocked (NDP dropped)                             |
| IPv6 SLAAC / RA renewal while blocked                                       | blocked                                           |
| DHCPv6 lease renewal                                                        | blocked (template 4 is inet only)                 |
| ocserv with `udp-port` ≠ `tcp-port`                                         | DTLS blocked, falls back to TLS (no limit stated) |
| IPv4 ARP                                                                    | unaffected (pf doesn't filter L2)                 |

### F3 — D4: reusing stored addresses is keyed on `profile_id` only

- Where: D4; `Controller::arm`; T10c.
- What: while the switch is active (after a drop, `Exited`), the user can edit the Profile's
  server URL or port, or flip `Allow local network`, in Settings and then click Connect. D4 sees
  the same `profile_id` and reloads the **stored** gateways and port. openconnect then gets
  `--resolve=<new host>:<old address>`: the Connect fails, or goes to the old server. The plan
  also doesn't say whether the request's `allow_lan` or the stored one is used, or whether the
  record is rewritten.
- Fixed looks like: reuse only when profile_id, host and port all match the active record
  (store the host: add a `host` key to the state file, parsed with the `ServerUrl` host grammar,
  never used in rules or argv; or keep it in memory and re-resolve after a restore). On a
  mismatch, resolve with the old rules up, as for another Profile. `allow_lan` always comes from
  the request, and a change rewrites the record. T10c gains rows for a changed host, a changed
  port and a flipped `allow_lan`.
- Class: a cache key narrower than the inputs the cached value depends on.

| shape                                                 | result                      |
| ----------------------------------------------------- | --------------------------- |
| same id, host edited                                  | stale gateways reused       |
| same id, port edited                                  | stale port in the pass rule |
| same id, `allow_lan` toggled                          | unspecified                 |
| same id after a Helper restart (record from the file) | host unknown to the record  |
| other id                                              | resolves (D4, covered)      |

### F4 — Restore (Helper start) errors have no outcome and no test row

- Where: Outbound order "Restore"; T10e; T26.
- What: `restore()` runs `-E` and `-f -` before `ready`, but the plan doesn't say what happens
  when either fails, times out, or the token is bad (for example pf is busy at boot). It doesn't
  say whether the Helper still serves, what `Status.kill_switch` reports, whether the state file
  is kept, or whether it retries. Checklist 8 asks for an outcome and a row for each provider
  error.
- Fixed looks like: a closed outcome per error, for example: keep the state file, keep in-memory
  `Active` (so the menu offers `Turn Off Kill Switch`), log the kind, retry on the next
  `Kick`/Arm, and serve peers anyway (otherwise the escape hatch is gone). T10e gains rows for
  `-E` exit 1, a bad token, `-f -` exit 1 and a stall past the deadline; T26 gets one binary row.
- Class: an error path of the fail-closed entry point with no outcome.

| shape                                       | result      |
| ------------------------------------------- | ----------- |
| `-E` exit ≠ 0 at restore                    | unspecified |
| `BadToken` at restore                       | unspecified |
| `-f -` exit ≠ 0 at restore                  | unspecified |
| pfctl stall at restore                      | unspecified |
| `write_state` error at restore (Valid path) | unspecified |

### F5 — The state directory is shared with 029, which specifies mode 0700; the plan creates it 0755

- Where: `platform/state_file.rs` `ensure()` (creates 0755; refuses only group/other write); D21
  rmdir.
- What: 029 (status Ready) puts `helper.toml` in the same
  `/Library/Application Support/dev.ofsazib.openconnect-ui/` with "dir 0700". If 032 merges first
  it creates the directory 0755, and 029's check or creation of that directory then conflicts.
  The Siblings table lists 029 only for Remove Helper, not as a second writer of the directory.
- Fixed looks like: create it 0700 root:wheel. `ensure()` accepts 0700 (and refuses any group or
  other bit, or decides 0755 explicitly with 029 named). Add a Siblings row "029 claim file, same
  dir", and change the uninstall rmdir rule to "only when empty".
- Class: a shared resource with two owners whose rules differ.

| shape                                      | result                                                                     |
| ------------------------------------------ | -------------------------------------------------------------------------- |
| 032 first, then 029 creates/checks the dir | mode mismatch (0755 vs 0700)                                               |
| 029 first (0700), then 032 `ensure()`      | accepted (no group/other write)                                            |
| uninstall rmdir with `helper.toml` present | kept (rmdir fails: non-empty), fine                                        |
| dir 0750 / 0705                            | accepted by "no group/other write" (read bits leak the gateways list; low) |
| symlinked dir                              | `DirRefused` (T18), fine                                                   |

### F6 — Siblings missing: user stop actions that don't send `Disconnect`, and 023's automatic `Disconnect`

- Where: Siblings table; D6.
- What: `ui_model` sends `CancelReconnect` (not `Disconnect`) when the user clicks the Profile
  that is reconnecting, and `CancelSignIn` for an SSO cancel. The switch stays up after both. Per
  D16 the menu then shows the escape item, but the plan should say so. 023 (Ready, not merged)
  adds "Disconnect when I join a trusted network", which goes through 009's `Disconnect` and will
  clear the switch without a user click. That contradicts D6's "only user clicks" and §2's "the
  Agent sends it only for user actions".
- Fixed looks like: Siblings rows: `CancelReconnect` (keeps rules; escape item, T32 row),
  `CancelSignIn` (keeps rules, or say otherwise), 024 hotkey toggle (a user Disconnect, clears),
  023 trusted-network auto-Disconnect (clears; note for the orchestrator to add to 023's doc), 036
  CLI `disconnect` (clears). D6's sentence becomes "the Agent sends it for the user's Disconnect,
  Quit-and-disconnect and OTP Cancel; 023's trusted-network disconnect will also clear it".
- Class: other routes with the same effect (they end "connected is desired").

| shape                                                 | result                      |
| ----------------------------------------------------- | --------------------------- |
| click on the reconnecting Profile (`CancelReconnect`) | rules stay; not listed      |
| SSO `CancelSignIn`                                    | not listed                  |
| 023 trusted-network auto-Disconnect                   | clears; not listed          |
| 024 hotkey toggle off                                 | user Disconnect; not listed |
| 036 `ocui disconnect`                                 | clears; not listed          |

### F7 — [wording] Known limits the plan implies but doesn't state

Add to the plan's Known limits and to the task doc §8 Known-limits row (exact text):

- `15. A Connect of a different kill-switch Profile while the switch is active must resolve its host with DNS blocked; unless the name is cached or an IP literal, it fails with KillSwitchFailed and the old rules stay (turn the switch off first).`
- `16. If the arm finishes after the start task's ARM_WAIT (12 s), Connect reports KillSwitchFailed while the rules and state file are up (fail closed; the menu offers Turn Off Kill Switch).`
- `17. While the Helper is down the menu shows Helper not running and no Turn Off Kill Switch item; the rules stay until launchd restarts the Helper (which restores them) or the Mac reboots.`
- `18. The gateway pass rule covers the server's HTTPS port only; a DTLS port that differs from it is blocked, and openconnect falls back to TLS.` (drop if F2 passes the DTLS port)

### F8 — [wording] Doc fixes missing for six task-doc sites (self-review item 7 marked pass)

Task doc `docs/03-backlog/tasks/p03-hardening-release/032-kill-switch-that-blocks-traffic-outside-the-tunnel-with-pf.md`:

- :35 `pass on \`lo0\`; pass on \`utun*\` interfaces;`→`pass on \`lo0\`; pass on \`utun0\`–\`utun63\`;`(D8). Also in that bullet,`pass to/from the local subnets`→`pass out to and in from the local subnets` (D17).
- :51 `menu: while active and not connected, status \`Kill switch on — internet blocked\` and an item \`Turn Off Kill Switch\` (sends \`KillSwitchOff\`)`→`menu: while active and idle, exited, suspended or disconnecting (no reconnect, sign-in or connecting row), status \`Kill switch on — internet blocked\`; whenever active and not connected, an item \`Turn Off Kill Switch\` (sends \`KillSwitchOff\` and cancels the Reconnect policy)` (D15, D16).
- :67 `rule load runs in the Tunnel task before spawn (5 s bound).` → `rule load runs on the Helper's kill-switch worker thread before spawn (5 s per operation; the start task waits at most 12 s).` (D22).
- :122-123 `(refused; LAN pass skipped with a warning)` → `(refused: that subnet alone is skipped with a warning; IPv4 prefixes below /8 and IPv6 below /16 are refused too)` (D18). The same bullet, after `(refused)`: add `; also IPv4-mapped, broadcast and multicast addresses` (D19).
- :126 `treated as \`active\` with the last safe rules (block all but loopback, DHCP and utun) until \`KillSwitchOff\``→`treated as \`active\` with the safe rules (block all but loopback, DHCP and utun0–utun63) under a fresh pf token (the file's token is never released) and the file replaced by a safe record, until \`KillSwitchOff\`` (D12).
- :53 and :99 (AC8): add `(Remove Helper: when 029 merges; Known limit 10)`. Also add a row for 029's doc, `docs/03-backlog/tasks/p03-hardening-release/029-install-the-helper-with-smappservice-from-the-signed-app.md:45-46`: `sent by \`Remove Helper\` before \`unregister()\`.`→`sent by \`Remove Helper\` before \`unregister()\`, after it cancels any reconnect and sends \`KillSwitchOff {}\` (task 032: flushes the pf anchor and deletes killswitch.toml in the same directory).`

### F9 — A token from an earlier boot is released (restore Valid path, uninstall)

- Where: T10e `Valid → … Release(old)`; D21 `-X <token>`; P5.
- What: pf enable tokens are kernel-generated values that are only meaningful within one boot.
  After a reboot, the token in a valid state file belongs to nobody, or may equal a token another
  pf user holds now. Releasing it can drop another app's pf reference, and pf turns off when the
  count reaches zero. That is exactly the hazard D12 avoids for tampered files, but the Valid path
  and uninstall don't avoid it.
- Fixed looks like: store the boot identity (`kern.bootsessionuuid`, or `kern.boottime`, as a
  typed key) in the state file. Restore and uninstall release the old token only when it matches
  the current boot; otherwise they skip the release (and log `stale_token`). T10e and T30 gain
  "other boot → no `-X`" rows.
- Class: releasing a reference you can't prove you own (sibling of P5).

| shape                                       | result                     |
| ------------------------------------------- | -------------------------- |
| reboot, valid file, restore                 | `-X <stale>` (plan)        |
| reboot, valid file, `make helper-uninstall` | `-X <stale>` (plan)        |
| Helper crash, same boot, restore            | release correct            |
| tampered file                               | never released (D12), fine |
| uninstall with token `"1;2"`                | refused (T30), fine        |

## Non-blocking notes

- accept: D20 keeps protocol version 2 (one-build precedent from 025/026); a mixed install answers `Malformed`.
- accept: Known limit 8 (`utun0`–`utun63` pass, so another VPN's tunnel too); a guard-scope limit, flagged.
- note: D21 runs `pfctl` from PATH; prefer `/sbin/pfctl` (the pinned-program rule), with an override for T30.

## Commands run

| command                                                                                             | exit |
| --------------------------------------------------------------------------------------------------- | ---- |
| git fetch origin                                                                                    | 0    |
| git log --oneline -3                                                                                | 0    |
| git rev-parse HEAD                                                                                  | 0    |
| grep (spec F16, register FR-NET-003/gap 10, general.md sections)                                    | 0    |
| grep -rn "Request::Disconnect\|Effect::Disconnect" crates/agent/src crates/core/src (sibling check) | 0    |
| sed -n (ui_model/mod.rs:800-860, 029 doc :40-50, general.md :130-200)                               | 0    |
