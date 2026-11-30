verdict: FAIL
mode: plan
pass_sha: 2ebf456

# 026 — plan review, round 1

Scope: task doc, `026-log-plan.md` @ 2ebf456, spec_refs sections, FR-NET-002 register row. Plan mode:
no source code read beyond doc-site greps, no tests, no make targets, no probes. To check D1 and D2 I
read Homebrew's vpnc-script (`/opt/homebrew/etc/vpnc/vpnc-script` lines 606–716, 1055–1070, 1120–1132).
Full gate not run, by policy (plan mode).

## Checklist

| item                            | result                                                                                                                                                                                              |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model / refusal shapes | pass: G1a, G1b, G2, G3, G4 each have a threat line, invariant, closed allow-list, a default refuse branch and an exact refusal; every §8b shape is in T2/T4 (core), T13/T17 (Helper), T21 (wrapper) |
| 2 Kinds                         | pass: mode, address family, reserved list, domain bytes and wrapper reasons are closed lists, each with its unlisted-kind outcome                                                                   |
| 3 Locks                         | N/A: no lock and no shared rows (the store's save path is unchanged)                                                                                                                                |
| 4 AC → test rows                | pass for the rows as planned; T19's "only v6" row changes under F1                                                                                                                                  |
| 5 Known limits                  | FAIL: Known limits 3 and 4 try to cover a requirement gap (F1); Known limit 8 is false (F2)                                                                                                         |
| 6 Siblings                      | minor: `crates/helper/src/tunnel/otp_tests.rs:542` env assert is not in T16's list (F4)                                                                                                             |
| 7 Doc fixes                     | FAIL: task doc §14 and §2 not covered; §8 row depends on the ruling (F3)                                                                                                                            |
| 8 Outbound order                | pass: decode, then pure env/argv build, then spawn; the wrapper validates before its first `export`                                                                                                 |
| 9 Stale text                    | F2 (false claim). "Needs a ruling" in D1/D2 is there on purpose and gets settled by F1                                                                                                              |

Self-review: items 5, 6 and 7 are marked pass but fail (F1/F2, F4, F3).

## Rulings

- **D1:** Built option refused (F1). Rule: option (c).
- **D2:** goes away under (c): `custom` always has at least one server, so `INTERNAL_IP4_DNS` is
  never empty. Drop Known limit 4 and D2's alternative.
- **D14 (1 MiB → 2 MiB):** accepted. The arithmetic holds: 1 004 100 + 100 × ~2 300 ≈ 1 234 000 > 1 048 576.
  The file stays bounded and is checked before parsing; T9 asserts the worst case lies between the old
  and the new cap, and T10 covers the boundary. `crates/core/tests/profile_store.rs:355`
  (`1_048_576` literal) is covered by T10's "constants instead of literals". The other `1 MiB`
  sites (import XML, SSO line, Helper output) are separate caps and must stay as they are.
- D3–D13, D15–D17: no objection.

## Findings

### F1 — D1/D2 "Built" does not deliver FR-NET-002 for IPv6 servers, which the app accepts (blocking)

- Where: plan D1, D2, D12, `DNS_HELP`, Known limits 3–4, T19 "only v6" row.
- What's wrong: §2 accepts IPv6 servers ("1–4 IP addresses, IPv4 or IPv6"), and FR-NET-002 / §1 promise
  that a Profile _replaces_ the gateway's DNS while connected. With the Built option:
  (a) an accepted IPv6 server is stored, shown, sent and validated three times, then silently ignored on
  macOS. That is dead data, and D4 refuses lists in `server` mode for exactly that reason.
  (b) `custom` with only IPv6 servers changes nothing: the Mac keeps its own DNS, the gateway's DNS
  is dropped and the custom search domains are not applied. A configuration the app accepts gives
  no override at all, so AC5 (`scutil --dns` shows the custom servers and domains) fails for it.
  A Known limit cannot excuse a required behaviour failing for an input the app's own validation lets in.
- Evidence (vpnc-script, read): macOS uses only `$INTERNAL_IP4_DNS` (resolv.conf `nameserver` loop at
  line 630, scutil `ServerAddresses` at 667/687, `networksetup -setdnsservers` at 712), and runs
  modify/restore only `if [ -n "$INTERNAL_IP4_DNS" ]` (1061, 1126). None of these sinks needs IPv4:
  resolv.conf `nameserver`, scutil `ServerAddresses` and `networksetup -setdnsservers` all take IPv6
  literals. The only IPv4-specific step is the split-tunnel `SERVICE_DNS` grep (662, 743), and it
  only reads the service's existing IPv4 servers, so it stays harmless.
- Fixed looks like (option c): in `custom` the wrapper sets `INTERNAL_IP4_DNS` = **every** Profile
  server in Profile order (IPv4 canonical, IPv6 in the D10 expanded form), space-separated, and
  `INTERNAL_IP6_DNS` = the IPv6 servers only (unset when there are none), so the BSD branch and
  any other reader still see them. `CISCO_DEF_DOMAIN` stays as D9/D12 say. AC3's "exactly the three
  variables" still holds. Plan edits:
  - D1 Built → (c); D2 → "N/A under D1 (c): `custom` needs ≥ 1 server, so `INTERNAL_IP4_DNS` is
    never empty".
  - D12 first sentence → "`custom`: `INTERNAL_IP4_DNS` = every server, Profile order, joined by one
    space; `INTERNAL_IP6_DNS` = the IPv6 servers (expanded form), or unset when there is none".
  - Remove Known limits 3 and 4 and renumber.
  - T19: "only v6 → `INTERNAL_IP4_DNS` = the expanded v6 servers, `INTERNAL_IP6_DNS` = the same";
    "v4 + v6 → `INTERNAL_IP4_DNS="9.9.9.9 2620:00fe:…:00fe 1.1.1.1"` in Profile order"; a mixed
    order row (v6 first).
  - `DNS_HELP` → "These servers answer every name while connected. An IPv6 server is unreachable
    on an IPv4-only Tunnel. In a split tunnel, a server outside the Tunnel's networks is reached
    outside the Tunnel unless a route covers it." This keeps §8's "documented in the Settings help
    text" true. T27 asserts that text.
  - Known limit (new): "scutil `ServerAddresses` and resolv.conf get IPv6 servers in the expanded
    text form; `scutil --dns` may show them compressed."
- Class: a value the app accepts at the boundary must reach its effect, or be refused at the
  boundary; never accepted and then dropped downstream.

| shape (custom)              | Built result                         | (c) result                                  |
| --------------------------- | ------------------------------------ | ------------------------------------------- |
| only IPv4                   | applied                              | applied                                     |
| IPv4 + IPv6                 | v6 ignored on macOS                  | all applied                                 |
| only IPv6                   | nothing applied, domains dropped too | applied                                     |
| only IPv6 + search domains  | domains not applied                  | applied                                     |
| IPv6 on an IPv4-only Tunnel | ignored                              | set but unreachable (§8, the user's choice) |

### F2 — [wording] Known limit 8: the NAT64 claim is false

- `026-log-plan.md` Known limits item 8: `64:ff9b::/96` has first group `0x0064`, so it lies
  **outside** `::/16` (first 16 bits zero). D5 and the wrapper's `0000:` check accept it.
- Old: ``NAT64 `64:ff9b::/96` addresses are refused (inside `::/16`).``
- New: ``NAT64 `64:ff9b::/96` addresses are accepted (outside `::/16`).``
- Also add `64:ff9b::808:808` to T1's accepted list, so the claim is tested.

| shape                | inside ::/16?                               |
| -------------------- | ------------------------------------------- |
| `::1`                | yes                                         |
| `::ffff:9.9.9.9`     | yes                                         |
| `::9.9.9.9` (compat) | yes                                         |
| `64:ff9b::808:808`   | no                                          |
| `100::1` (discard)   | no (accepted, Known limit 8 should list it) |

### F3 — [wording] Task-doc Doc fixes incomplete and depend on the ruling

Orchestrator applies to `docs/03-backlog/tasks/p02-auth-automation/026-per-profile-dns-servers-and-search-domains.md`:

- Plan Doc-fixes row 1 (§8 first bullet): **drop**. Under F1 (c) the existing text is true.
- Plan Doc-fixes row 2 → old `add Known limits 3–8 above as items 3–8` → new
  `add Known limits 5–8 above (after F1 renumbering: split-tunnel DNS route, DomainName with several words, networksetup Empty on disconnect, closed reserved list) as items 3–6`.
- §2 wrapper bullet, old:
  `strict pattern, and sets \`INTERNAL_IP4_DNS\` / \`INTERNAL_IP6_DNS\` (space-separated) and`new:`strict pattern, and sets \`INTERNAL_IP4_DNS\` (every server, Profile order — vpnc-script's macOS branch reads only this one and takes IPv6 too), \`INTERNAL_IP6_DNS\` (the IPv6 servers), space-separated, and`
- §14 vpnc-script bullet, old:
  `- vpnc-script: applies \`INTERNAL_IP4_DNS\`, \`INTERNAL_IP6_DNS\`, \`CISCO_DEF_DOMAIN\` on connect and restores the previous DNS on disconnect (macOS via \`scutil\`).`new:`- vpnc-script: on macOS applies \`INTERNAL_IP4_DNS\` (IPv4 or IPv6 addresses) and \`CISCO_DEF_DOMAIN\` on connect and restores the previous DNS on disconnect (via \`scutil\`, resolv.conf and \`networksetup\`), both only when \`INTERNAL_IP4_DNS\` is non-empty; \`INTERNAL_IP6_DNS\` is read only by its BSD branch.`
- Plan row for `packaging/vpnc-wrapper.sh:1-43` header: add "INTERNAL_IP4_DNS carries every server (D1 c)".

### F4 — [wording] T16 misses one existing env assert (sibling)

- `crates/helper/src/tunnel/otp_tests.rs:542` asserts `"OCUI_ROUTING_MODE=server"` in a child env,
  but T16's list doesn't include it.
- Plan T16, old: ``existing env asserts (`tunnel_e2e.rs:198`, `tunnel/tests.rs:204,1126,1371`) gain `OCUI_DNS_MODE=server` ``
  new: ``existing env asserts (`tunnel_e2e.rs:198`, `tunnel/tests.rs:204,1126,1371`, `tunnel/otp_tests.rs:542`) gain `OCUI_DNS_MODE=server` ``

## Notes (non-blocking)

- accept: D15 no IPC bump (same reasoning as 025 D11; Agent and Helper ship together).
- accept: D14 cap raised to 2 MiB (bounded and checked before parsing; T9/T10).

## Commands run

| command                                                                               | exit |
| ------------------------------------------------------------------------------------- | ---- |
| git fetch origin                                                                      | 0    |
| git log --oneline -1 2ebf456                                                          | 0    |
| git status --short                                                                    | 0    |
| grep (doc sites: `1 MiB`, `OCUI_ROUTING_MODE`, `schema_version`, FR-NET-002, README)  | 0    |
| grep/sed /opt/homebrew/etc/vpnc/vpnc-script (DNS variables, lines 606–716, 1055–1132) | 0    |
