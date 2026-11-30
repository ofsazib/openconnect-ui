verdict: PASS
mode: normal
pass_sha: 37b92c3a1b3181fef8ade7586357ab413c01fdd8

# 025 — review, round 1 (normal, run: quick)

Full gate not run, by policy; run level quick: no preflight, no baseline, no `test-related`.
New and changed tests run by binary / module filter instead (below).

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## Tests

| run                                                                                                                                                                                                                                                                                                                               | result                                  |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| `helper --test vpnc_wrapper` (T20–T26, T20a, T22a, T23a; `/bin/sh -c` and `/bin/dash`)                                                                                                                                                                                                                                            | 8 passed                                |
| binaries `install_script`, `hostile`, `tunnel_e2e`, `profile_store`, `import_xml`, `settings_worker`, `menu_flow`, `profiles_startup`; core lib `routing`/`codec`/`settings_model`/`ipc::message`/`ipc::wire`/`openconnect::`/`trust_model`/`import::cmdline`/`profile::model`; helper lib; agent lib `settings_view`/`sso_tests` | 489 passed (4 slow), 0 failed           |
| `cargo fmt --check`, `clippy -D warnings` (all targets, all features), `cargo check --no-default-features`                                                                                                                                                                                                                        | clean                                   |
| `make security`                                                                                                                                                                                                                                                                                                                   | only `gitleaks (commits)`: known KF-004 |

Test table: every row's test exists and ran green; renames per the plan's _Build notes_ (T8 rows in
`profile_store.rs::bad_files`, T10 = `ipc::message::tests::routing_shapes_on_the_wire`, T12 folded into
`every_field_combination_matches_the_token_list` (336 cases) + `script_is_pinned_and_url_is_normalized`,
T15 pass row in `v9_fake_returns_the_handle`). No gap against §6, §8, §8b, §9b, §13, `fr_refs`.

## Plan-review flag (D9)

`packaging/vpnc-wrapper.sh:69-79` `present()`: the `else` arm saves `$?`, returns 1 only for status 1
and otherwise ends in `refuse "$1"`. Confirmed by reading and by a probe on a copy with
`/usr/bin/printenv` replaced by a fake returning 2 for `OCUI_EXTRA_3` only: `vpnc-wrapper: refused
OCUI_EXTRA_3`, exit 3, fake vpnc-script not run (`/bin/sh`, `/bin/dash`); status 1 for the same name
continues to the vpnc-script.

## Findings

None blocking.

## Probes (new; all as expected)

| probe                                                                                                                                                                                                                                                                                                                       | result                                                                   |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| wrapper values: `10.00.0.0/16`, `10.0.0.0/-8`, `10.0.0.0//8`, leading / trailing space, trailing tab, `10.0.0.0/8 10.1.0.0/16`, `*`, `10.*.0.0/8`, `1e1.0.0.0/8`, `128.0.0.0/1`, `126.0.0.0/7`, `169.254.0.0/15`, `240.0.0.0/4`, 5-digit IPv6 group, uppercase IPv6, compressed IPv6, `ff00:…/16`, `0000:…/16`, `…0001/127` | refused, exit 3, script not run                                          |
| wrapper accepts what the Agent accepts: `223.255.255.0/24`, `240.0.0.0/8`, `1.0.0.0/8`, `169.253.0.0/16`, `0001:0…/16`, `fec0:0…/16`, `2001:0db8:…:0001/128`                                                                                                                                                                | accepted (IPv6 dropped without gateway IPv6, KL8)                        |
| wrapper lists: dup across lists, `OCUI_INCLUDE_1` without `_0`, gap in extras, server + include, `OCUI_INCLUDE_64` alone, 64+64 entries (128 routes, 0.58 s), 64+64 + `OCUI_INCLUDE_64`                                                                                                                                     | refused / accepted / refused as the header says                          |
| wrapper mode: `Only`, empty, absent, `only\n`                                                                                                                                                                                                                                                                               | refused `OCUI_ROUTING_MODE`                                              |
| server counts: `CISCO_SPLIT_INC` = `1 2`, `01`, `99999`, empty; `CISCO_IPV6_SPLIT_INC=$(id)` without gateway IPv6                                                                                                                                                                                                           | refused                                                                  |
| server split append (2 server entries + 1 extra); `only` over a server list with `_PROTOCOL` and `CISCO_SPLIT_EXC*`                                                                                                                                                                                                         | appended at index 2; server INC entries cleared, EXC untouched           |
| unknown names `OCUI_INCLUDE_00`, `OCUI_INCLUDE_x='$(id)'`, `OCUI_SCRIPT`; `IFS=.` in env                                                                                                                                                                                                                                    | ignored; routes set normally                                             |
| `Cidr::parse`: fullwidth digit, trailing NUL, `::ffff:10.0.0.0/104`, `::ffff:a00:0/104`, `2001:0db8::/32`, `/032`, `%1` scope, `[…]/32`, `febf:ffff::/32`, `fec0::/10`, `1.0.0.0/7`                                                                                                                                         | refused (BadFormat / Reserved / NotCanonical / OutOfRange)               |
| `Routing::check`: mode `""`, `SERVER`; duplicate in `extra`; same IPv6 net in both lists                                                                                                                                                                                                                                    | `NotInList`; `Duplicate` at the later index                              |
| `profiles.toml`: v3 `routing = [1]`, `routing.script`, `mode = 1`, `mode = {a=1}`, nested `include`, v2 with `routing`, v4; dotted keys `routing.mode`; `[profile.routing]` with a refused entry on its own line                                                                                                            | WrongType / UnknownKey / Unsupported; dotted keys load; error at line 12 |
| wire `Connect`: `include: null`, `mode: "server\0"`, duplicate `mode` key, 100 kB include string                                                                                                                                                                                                                            | `Malformed`                                                              |
| wire `Connect`: 64 extras; 64 + 64 (2.1 kB, far under `MAX_FRAME_LEN` 64 KiB)                                                                                                                                                                                                                                               | decoded                                                                  |

Sibling table (Guard 1, wrapper layer: "only a canonical in-range non-reserved CIDR at a gap-free index
below 64 reaches vpnc-script"):

| shape                                    | result                |
| ---------------------------------------- | --------------------- |
| shell metacharacters / spaces / globs    | refused               |
| non-canonical numbers (leading 0, `+/-`) | refused               |
| short / overlong IPv6 forms              | refused               |
| reserved supersets (`/1`, `/7`, `/15`)   | refused               |
| index shapes (gap, 64, `00`, `x`)        | refused or never read |

## Notes (non-blocking)

- Accept: AC7 "not root-owned" for the wrapper is covered by the shared pure rule (`pin.rs`
  `NotRootOwned`) applied through the same `check_file`; planting a wrapper with another owner
  next to an openconnect copy the required uid owns needs root (T15 doc comment).
- Accept: a Profile stored in `server` mode, switched to `Only`, given a row and switched back is
  dirty (hidden `include` rows differ from the baseline) although Save would write the same Profile;
  `on_saved` reselects, so the form is clean after a Save. UX only.
- Accept: `RoutingInput`'s `Debug` prints the raw `mode` string (same convention as `auth` /
  `protocol` in `ProfileInput`); no network value is printed.
- Accept: the wrapper's `$0` rule allows `..` segments; `$0` is the constant `VPNC_WRAPPER` from
  argv, never a Profile value.
- Defer (implementer's note, new task): `scripts/app-related.mjs` may not select `helper`'s
  `vpnc_wrapper` tests for a diff touching only `packaging/vpnc-wrapper.sh`.
- QA (016): AC8 and Known limit 6 (openconnect aborts on a non-zero script exit at
  `pre-init` / `connect`) stay human QA.

## Commands run

| command                                                                                                                             | exit            |
| ----------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| `git fetch origin`; `git diff origin/dev...HEAD` (stat, per path); `git rev-list --count HEAD..origin/dev` (0)                      | 0               |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>`                                                              | 1 (reuse: no)   |
| `make x CMD="cargo nextest run -p helper --all-features --no-fail-fast --test vpnc_wrapper"`                                        | 0               |
| `make x CMD="cargo nextest run --workspace --all-features --no-fail-fast -E '<changed binaries and modules>'"`                      | 0               |
| `make x CMD="cargo fmt --all --check && cargo clippy … -D warnings && cargo check --workspace --all-targets --no-default-features"` | 0               |
| wrapper probes (`/bin/sh -c`, `/bin/dash`, temp copies under `/tmp`, deleted)                                                       | —               |
| `make x CMD="cargo test -p ocui-core --test zz_rev025_probe -- --nocapture"` (temp probe file, deleted)                             | 0               |
| `node scripts/claims-scan.mjs`                                                                                                      | 0               |
| `make security`                                                                                                                     | 2 (KF-004 only) |
