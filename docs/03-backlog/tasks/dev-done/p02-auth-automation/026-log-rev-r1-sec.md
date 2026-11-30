# 026 — review log, round 1, security pass

verdict: PASS
mode: security
pass_sha: ea0d85d32d5688df6ce5c37ad2ffbb71eb9e029e

Scope (reviewer-rare _Security pass_): steps 1–2, step 4b probes, checks h, i, k on the security
surface: Profile DNS values crossing Agent → wire (`ProfileWire.dns`) → Helper child env
(`ProfileEnv`) → root-run `packaging/vpnc-wrapper.sh` → vpnc-script. Full gate not run, by policy;
run level quick: no test-related, no preflight. 4.0 reuse check / 4.1 / 4.2 not run: the security
pass skips them (the normal review runs them). Known failures KF-003, KF-004 not counted.

## Findings

None blocking.

## Probes (wrapper run as openconnect does: `/bin/sh -c <path>` and `/bin/dash -c <path>`, `env -i`, fake vpnc-script dumping DNS / OCUI_* vars)

| probe                                                                                                                                                                                                              | sh (bash)                                                      | dash                  |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------- | --------------------- |
| custom 9.9.9.9 + corp.example, gateway INTERNAL_IP4_DNS=10.0.0.1                                                                                                                                                   | runs; IP4_DNS=9.9.9.9, DEF_DOMAIN=corp.example, no OCUI_* left | same                  |
| server mode, gateway IP4_DNS + DEF_DOMAIN                                                                                                                                                                          | runs; both untouched                                           | same                  |
| custom v4 only, gateway INTERNAL_IP6_DNS + CISCO_DEF_DOMAIN set                                                                                                                                                    | runs; both gateway values unset                                | same                  |
| OCUI_DNS_MODE absent / empty / `CUSTOM` / `custom `                                                                                                                                                                | rc 3, not run                                                  | same                  |
| server `1.1.1.1; id`, `$(id)`, `8.8.8.8\n`, `8.8.8.8\n9.9.9.9`                                                                                                                                                     | rc 3, not run                                                  | same                  |
| server 127.0.0.1, 0.0.0.0, 224.0.0.1, 239.255.255.255, 255.255.255.255, 240.0.0.1, 255.0.0.1, 169.254.1.1                                                                                                          | rc 3                                                           | same                  |
| server 010.1.1.1, 1.1.1.01, 1.1.1.256, 1.1.1, 0x01.1.1.1, 1.1.1.1., ` 1.1.1.1`, `1.1.1.1 `, 1.1.1.1/32, empty                                                                                                      | rc 3                                                           | —                     |
| server v6 fe80::1, fe80:…:0001 expanded, febf:…, ff02:…, ::1 / ::ffff:0101:0101 expanded, upper-case hex, compressed, 7 or 9 groups, `%en0`, `/64`                                                                 | rc 3                                                           | —                     |
| server v6 2620:00fe:…:00fe, fec0:…, 0001:…, 100.64.0.1                                                                                                                                                             | runs (documented closed list, Known limit 6)                   | —                     |
| 5th server (OCUI_DNS_4), gap (0, 2), duplicate                                                                                                                                                                     | rc 3 refused at that name                                      | same                  |
| custom no server; server mode with OCUI_DNS_0 / OCUI_SEARCH_0                                                                                                                                                      | rc 3                                                           | same                  |
| domain -x.com, x..com, a.com., .a.com, 64-byte label, 254-byte name, exa mple.com, _.com, a._, [a].com, ?.com, A.com, x-.com, a.-x, 1.2.3.4, a.123, a_b.com, `a.com$(id)`, tab, é.com, a.b-, trailing \n, `-`, `.` | rc 3                                                           | spot-checked 6 = same |
| domain 253-byte name, corp, xn--bcher-kva.example                                                                                                                                                                  | runs                                                           | —                     |
| 9th domain (OCUI_SEARCH_8), gap, duplicate                                                                                                                                                                         | rc 3                                                           | same                  |
| LC_ALL=en_US.UTF-8 + ä.com                                                                                                                                                                                         | rc 3                                                           | same                  |
| IFS=. injected in env                                                                                                                                                                                              | IFS reset; runs correctly                                      | same                  |
| OCUI_DNS_5, OCUI_SEARCH_9, OCUI_FOO                                                                                                                                                                                | pass through unread (as the header states)                     | same                  |
| reason=disconnect                                                                                                                                                                                                  | same values as connect (restore symmetric)                     | same                  |
| cross-layer: env forms of core-accepted 1::, 64:ff9b::1.2.3.4, 100::1, 100.64.0.1, ab--cd.com, x.xn--9ca, xn--e28h.com, a.1a                                                                                       | all accepted by the wrapper (no core/wrapper drift)            | same                  |

Core parse probe (temporary test, deleted): 28 server and 34 domain shapes through
`DnsServer::parse` / `SearchDomain::parse`, incl. full-width digits/dots, U+3002/U+FF0E/U+FE52
trailing dots, ZWSP, soft hyphen, RTL override, emoji, ß, ℂ, combining marks, bad punycode
(`xn--zz`, `xn--`). Every accepted output is ASCII LDH (or a std-formatted IP); every
hostile/meta-char shape refused. Helper decode: `hostile::connect_with_bad_dns_is_malformed_and_spawns_nothing`
(all §8b shapes × Connect password / cookie / ProbeFingerprint) and the 12 `vpnc_wrapper` tests: pass.

Guard mechanism: by construction (private-field `DnsServer` / `SearchDomain`; env values built
from parsed `IpAddr` and idna output, never raw text), plus fail-closed default in the wrapper
(`custom`/`server` closed list, everything else exit 3). vpnc-script's Darwin branch uses
`$INTERNAL_IP4_DNS` / `$CISCO_DEF_DOMAIN` unquoted (scutil heredoc, networksetup); values are
IP / LDH only, so no word-split or glob effect; it ignores CISCO_SPLIT_DNS.

## Checks

- h: `make security` exit 2 only on gitleaks history `tests/it/ocserv/it-user.env` (KF-004);
  gitleaks dir, cargo audit, cargo deny, osv-scanner, semgrep clean. No secret in the diff; no new
  log line in `crates/*/src`; `Dns`, `DnsInput`, `DnsServer`, `SearchDomain` Debug print counts /
  family only.
- i: threat-model.md, app.md, ADR 0008, wrapper header claims checked against code and probes: true.
- k: no tags needed.

## Notes (non-blocking)

- accept: `DnsEnv` / `ProfileEnv` derive `Debug` that prints values (servers, domains); never
  formatted outside tests, same as 025's `RoutingEnv`; values are not secrets.
- accept: `0001::/16`-style IPv6 servers (e.g. `1::`) pass core and wrapper; the reserved list
  is closed and documented (Known limit 6).

## Commands run

| command                                                                                                                                       | exit            |
| --------------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| `git fetch origin`                                                                                                                            | 0               |
| wrapper probe harness (`/bin/sh -c`, `/bin/dash -c`, ~90 rows above)                                                                          | 0               |
| `make x CMD="cargo test -p ocui-core --test zz_rev026_probe -- --nocapture"` (temp file, deleted)                                             | 0               |
| `make security`                                                                                                                               | 2 (KF-004 only) |
| `make x CMD="cargo build -p ocui-test-support --bins && cargo nextest run -p helper -E 'test(connect_with_bad_dns) \| binary(vpnc_wrapper)'"` | 0 (12 passed)   |
