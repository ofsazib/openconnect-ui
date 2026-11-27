# 026 — implementation log, round 1

run: quick · mode: build · plan review: passed (`026-log-rev-r1-plan2.md`)

## Commands run

| command | exit | SHA |
| ------- | ---- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`: origin/dev not moved) | a2d2746 |
| `make x CMD="cargo fmt --all -- --check && cargo clippy -p ocui-core -p helper -p agent -p ocui-test-support --all-targets --all-features -- -D warnings"` | 0 | be132c2 |
| `make x CMD="cargo build -p ocui-test-support --bins && cargo nextest run -p ocui-core -p helper -p agent --no-fail-fast -E 'test(/profile::\|settings_model::\|ipc::\|openconnect::\|import::\|trust_model::\|platform::process::\|tunnel::\|ui::settings_view::\|runtime::sso::/) \| binary(profile_store) \| binary(/import_/) \| binary(hostile) \| binary(tunnel_e2e) \| binary(vpnc_wrapper) \| binary(settings_worker) \| binary(menu_flow) \| binary(profiles_startup)'"` | 0 (593 passed) | be132c2 |
| `make security-db` | 0 | be132c2 |
| `make security` | 2 (gitleaks commits: `tests/it/ocserv/it-user.env` in a4466e6 only, KF-004; cargo audit, cargo deny, osv-scanner, semgrep, gitleaks dir clean) | be132c2 |
| `make x CMD="RUSTDOCFLAGS='-D warnings' cargo doc --no-deps -p ocui-core -p agent -p helper"` | 101 (errors only in files outside the diff: `import/mod.rs`, `server/connection.rs`, `cli.rs`, `runtime/probe.rs`, `settings_view.rs:30` `PasswordBuffer`) | a2d2746 + uncommitted |
| red check: `tests/vpnc_wrapper.rs` T19, T21, T22 against `origin/dev:packaging/vpnc-wrapper.sh` | 3 failed (T20 passes: `server` is unchanged in both) | a2d2746 + swapped wrapper |
| `node scripts/claims-scan.mjs` | 0 (108 lines; 12 outside the task logs, cleared below) | a2d2746 |

| files edited | |
| ------------ | - |
| new | `crates/core/src/profile/dns.rs`, `profile/dns_tests.rs`, `openconnect/dns_env.rs`, `openconnect/profile_env.rs`, `settings_model/dns_tests.rs` |
| core | `profile/{codec,codec_tests,field,mod,model,routing}.rs`, `ipc/{message,session,test_fixtures,wire}.rs`, `openconnect/{args,mod,sso}.rs`, `import/cmdline.rs`, `settings_model/{form,mod,tests,text}.rs`, `trust_model/tests.rs`, `tests/profile_store.rs` |
| helper | `platform/process.rs`, `tunnel/{start,probe,tests,otp_tests}.rs`, `tests/{common/mod,hostile,tunnel_e2e,vpnc_wrapper}.rs` |
| agent | `ui/settings_view.rs`, `runtime/sso_tests.rs`, `tests/{menu_flow,profiles_startup,settings_worker}.rs` |
| other | `packaging/vpnc-wrapper.sh`, `app.md`, `threat-model.md`, `architecture.md`, ADR 0008, `026-log-plan.md` (Test table statuses) |

## Not run

| what | why |
| ---- | --- |
| `make check`, `make test`, `test-related`, preflight | run level quick (closed list) |
| AC5 / QA with a real gateway (`scutil --dns`) | human QA (016): needs root and a gateway |
| `tests/boundaries.rs::core_has_no_os_or_runtime_dependency` | fails on origin/dev already: its allow-list lacks `quick-xml` (task 033); this diff adds no dependency; out of scope |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| ------- | ----- | ---------------- | -------------- |
| `ProfileInput` gained `dns` | every struct literal of `ProfileInput` | compiler: `import/cmdline.rs`, `ipc/{message,test_fixtures,wire}.rs`, `openconnect/{args,sso}.rs`, `settings_model/{form,tests}.rs`, `trust_model/tests.rs`, `codec_tests.rs`, `model.rs`, `helper/tunnel/tests.rs`; `xml.rs` uses `..Default` | fixed; T30 import equality covers the default |
| wire Profile gained required `dns` | hand-built wire JSON | `grep -rn '"routing": {'`: `ipc/test_fixtures.rs`, `helper/tests/common/mod.rs`, `tunnel_e2e.rs:527` (64 KiB frame), `message.rs` literals ×2 | fixed; `connect_frame_at_64k_is_accepted`, T13 |
| frame-size bound with more Profile data | largest-frame tests | `runtime/sso_tests.rs::largest_cookie_frame_fits` (025 T11), `tunnel_e2e::connect_frame_at_64k_is_accepted` | extended with full DNS; pass |
| child env gained `OCUI_DNS_MODE` | exact env asserts | `tunnel/tests.rs:204,1126,1371`, `tunnel/otp_tests.rs:542`, `tunnel_e2e.rs:198`, `process.rs` T93, T38b | all updated; pass |
| schema version 4 now read | tests using 4 as "unsupported" | `codec_tests.rs`, `tests/profile_store.rs:226,362`, `agent/tests/profiles_startup.rs:81` | moved to 5; pass |
| wrapper requires `OCUI_DNS_MODE` | every 025 wrapper case | `vpnc_wrapper.rs` all rows (T23) | added explicitly, not injected |
| wrapper unset list | names unset but never read | `OCUI_DNS_5..8` would have been unset | narrowed to `OCUI_DNS_0..4`, `OCUI_SEARCH_0..8`; probe: `OCUI_DNS_5`, `OCUI_SEARCH_9` pass through |
| `[a-z]` range in a shell `case` | locale-dependent bracket ranges | new `check_domain` lists letters one by one; 025's `check_v4`/`check_v6` use `[0-9a-f]` (openconnect runs with `LC_ALL=C`, task 018) | new code fixed; probe with `LC_ALL=en_US.UTF-8`: `Corp.example` refused; 025 sites left (C locale by construction) |
| list validator (count, entry, duplicate) | Settings and core list checks | `Routing::check`, `validate_routing`, `Dns::check`, `validate_dns` | DNS ones tested T5, T25 |

## Notes

| line | cleared by |
| ---- | ---------- |
| `threat-model.md:41` "validated in the Agent, at the Helper's decode and again in the wrapper, and runs only the" | T25 (Agent), T13/T17 (Helper decode), T21 (wrapper); "runs only" is 025's T25 |
| `app.md:125` "re-validates the `OCUI_*` routes and DNS values" | T21 |
| `vpnc-wrapper.sh:11-12` "(all by /usr/bin/printenv: exit 0 present, 1 absent, any other status refused)" | 025's present-helper tests; DNS names use the same helper (T21 rows) |
| `vpnc-wrapper.sh:15-16` "… and the OCUI_* names listed above (unset before vpnc-script runs; any other OCUI_* name passes through unread)" | T19 (`OCUI_` empty at the fake), T22 + probe (`OCUI_DNS_FOO`, `OCUI_DNS_99`, `OCUI_SEARCH_X`, `OCUI_DNS_5`) |
| `vpnc-wrapper.sh:33` "(no empty label: no leading, trailing or doubled \".\"), whose last label is not all digits" | T21 rows `-x.com`, `x..com`, `a.com.`, `a.b.c.1` |
| `vpnc-wrapper.sh:50-51` "INTERNAL_IP4_DNS = every server in Profile order … (IPv6 servers too: vpnc-script's macOS branch reads only this variable, and its sinks take IPv6)" | T19 rows (v4+v6 order, v6 first, only v6); the vpnc-script claim: plan review F1 read of lines 630, 667, 687, 712 |
| `vpnc-wrapper.sh:56` "CISCO_SPLIT_DNS is never touched" | T20 (byte-equal), T19 (in the "every other variable" compare) |
| `vpnc-wrapper.sh:57` "Routing and DNS run the same for every reason" | T19 loop over the five reasons |
| `vpnc-wrapper.sh:274` "read_dns: reads OCUI_DNS_0..4 …" | T21 (`OCUI_DNS_4` refused), T19 |
| Rust doc lines (scan does not list them) "only constructor", "closed list" in `dns.rs`, `dns_env.rs`, `profile_env.rs` | private fields (compile); T2/T4 default-branch rows; T14 closed name list |

| note for the orchestrator | |
| ------------------------- | - |
| deviations from the plan | T4 `1.1.1.1; id` as a domain → `Whitespace` (the space check runs first), `1.1.1.1;id` → `BadFormat` both asserted; T7 whole-list refusal without a `servers` key reports the `[profile.dns]` header line (8), not the `mode` line |
| clippy | `ipc/session.rs` `Step`: `#[allow(clippy::large_enum_variant, reason)]` (`Tunnel` carries the bigger `ProfileWire`); `settings_model::update` routes both list sections through one `on_lists` arm (length lint) |
| test-first | core and wrapper tests written before or with the code; the wrapper's red was shown against the 025 wrapper (row above); T20 passes on both by design |
| `make security` | red only on KF-004 (history), as in 019, 020 and 025 |
| `boundaries.rs` pre-existing failure | needs a task: add `quick-xml` to its allow-list (task 033 added the dependency) |
