# 007 — review log, round 1, security pass

verdict: PASS
mode: security
pass_sha: 8128dbb8915498dccda7d0c172d70915e9384ea6

Scope: only the security surface (reviewer-rare _Security pass_): Guard 1 (parser, per-stream closed tables, R14), Guard 1b (signals only in `Running`), Guard 2 (`Subscribe` stream), Guard 3 (no line text / IP / pin in logs), checks h, i, k. Not reviewed here: 4.1–4.2 test runs, checks a–g (the normal review covers them). Full gate not run, by policy. `run: quick`: no preflight, baseline or test-related.

## 4.0

Not run: a security pass skips 4.1–4.2, and the normal round-1 review runs them.

## Findings

None blocking.

## Probes (all new; temporary files `crates/{core,helper}/tests/zz_rev007_probe.rs`, deleted)

| probe | result |
| --- | --- |
| P1 stdout `Configured as 10.0.0.5, with SSL` / `::ffff:1.2.3.4` | Connected (expected) |
| P1 near misses: trailing `\r`, `/24` on IPv4, `fe80::1%en0`, `/129`, `/0064`, `/+64`, `010.0.0.1`, lowercase, BOM, tab, double space, NUL | None |
| P1 on stderr, P4 on stdout, P5 on stdout | None (R14 holds) |
| P5 `Login failed\r`, `Login failed. `, ANSI-prefixed | None |
| P4: 11 digits, `-1`, Arabic-Indic digit, trailing text, trailing `\r`, `$(touch …)` pin | None |
| P3 without hint; hint + blank + pin; hint with `\r`; hint on stdout + pin on stderr | None |
| hint then a 5000-byte `--servercert <pin>AAAA…` line; 4096-byte-prefixed hint | None (cut prefix not a valid pin / hint) |
| 4096 / 4097 filler + `Login failed` on one line | None (cut tail never matched) |
| hint + pin + `Login failed` fed byte by byte | `[CertUntrusted, AuthFailed]`, same as whole feed |
| `\xff` inside a pin after the hint | None |
| 1 MiB with no newline (128 × 8 KiB); 100 000 `x\n` lines | no signal; capacity stays 4096; counter 100 000 |
| `decode_request`: `Subscribe` + extra field, duplicate `type`, `subscribe`, `Subscribe `, field before `type`, `since:null`, array, `StateChanged` as request | Malformed / UnknownCommand as expected |
| `decode_reply` (Agent side): bad pin, scoped IPv6, unknown field in state / in reason | refused; error text holds no input |
| Helper: after `Subscribe`, each of Connect, Subscribe, Status, Disconnect, zero length, `0xffffffff` length, non-UTF-8 body, unknown command | Malformed ×5 / FrameTooLarge / Malformed / UnknownCommand, then EOF; no child spawned; Status `Idle` |
| Helper: 4 subscribers dropped abruptly → 4 new ones | accepted (slots freed) |
| Helper: 4 subscribers half-close (write) → 4 new ones | accepted |
| Helper: 4 subscribers send 1 header byte and stall (read timeout 400 ms) | fifth refused `TooManySubscribers` while stalled; all 4 closed without reply < 5 s; 4 new ones accepted |
| Helper: a never-reading subscriber while 300 `Configured as` lines publish | `Status` on another connection answers throughout; Tunnel reaches its exit |
| Helper at `--log-level trace`: unparseable IPs, `fe80::1%en0`, `Connected as` IP, 150 IPs, ANSI and NUL lines, CertMismatch pin exit read by `Status`, a refused fifth subscriber, a non-reading subscriber | stderr holds none of the IPs, pin, line text or password; `state_changed` present (positive control); final state `Exited{CertMismatch}` |
| `make security` | exit 0 (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep clean; DB linked from the main checkout) |

Class / sibling summary: Guard 1 default branch (`Parser::line` last arm → `None` + count) refused every off-table shape tried (> 30); Guard 2 refused every post-`Subscribe` frame shape (8) and freed slots on all 3 leave paths; Guard 3 held on 9 planted values across 6 log paths.

## Checks

- h: `make security` clean; no new `unsafe`; no new dependency (only `nix` as a test-support dev-dependency, already in the workspace); argv unchanged (no secret reaches argv/env); no new log site formats an IP, pin, `Fingerprint` or line text (`kind()` everywhere; `Signal`, `ExitReason`, `TunnelState` Debug redacted). Peer UID check runs before `Subscribe` like every command. Baseline: Deny by default (Subscribe only after Hello, from the allowed UID), Validate at the boundary (`deny_unknown_fields`; pins decoded through 001's rule; std `IpAddr` refuses scope ids), No personal data in logs (probed), Secure storage (nothing stored) — hold.
- i: `app.md:109-112` and README:4 match the code; `app.md:111` "any frame after it is refused and the connection closed" held for 8 frame shapes; `process.rs` / `parser.rs` "never line text" / "Nothing here logs" held under the trace probe.
- k: Guards 1–3 are security guards; no bypass found.

## Notes (non-blocking)

- accept: Known limit 3 (gateway stderr text forging P2–P6, incl. a gateway-chosen pin) is stated; 013 must show a captured pin as unverified — defer to 013 (its task doc should carry that as an AC).
- accept: R14 rests on nothing gateway-controlled reaching openconnect's stdout as a line start; the pinned vpnc-script inherits stdout but prefixes the banner lines with `| `. A change of the pinned script, or a future openconnect version printing gateway text at `PRG_INFO`, would reopen P1 forging; 016's ocserv integration test is the natural place for a regression row.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git diff origin/dev...HEAD --stat` / per-path diffs | 0 |
| `make security` (without DB) | 2 |
| `ln -s <main>/.security-db .security-db && make security` | 0 |
| `make x CMD="cargo nextest run -p ocui-core --test zz_rev007_probe --no-fail-fast"` (5/5) | 0 |
| `make x CMD="cargo nextest run -p helper --test zz_rev007_probe --no-fail-fast"` (3/3) | 0 |
| `make x CMD="cargo nextest run -p helper --test zz_rev007_probe --no-fail-fast -E 'test(probe_logs)'"` (1/1) | 0 |
| `node scripts/claims-scan.mjs` | 0 |
| `rm` probes and `.security-db` link; `git status --short` (only review logs untracked) | 0 |
