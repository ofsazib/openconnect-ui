verdict: FAIL
mode: security
pass_sha: d3bd229

# 013 — security review, round 1

Scope: security surface only (Security pass): steps 1–2, 4b probes, checks h, i, k. 4.0–4.2 and checks a–g are skipped by policy (the normal review covers them). Full gate not run, by policy; run level quick, so no test-related.

## Findings (most severe first)

### F1 — Guard 2: a probe's pin is bound to the Profile as it is when the pin arrives, not to the server that presented it

- `crates/agent/src/runtime/probe.rs` (`ProbeOutcome::Pin(ProfileId, Fingerprint)` carries no server), `crates/core/src/trust_model/mod.rs` (`Idle`+`ProbePin` builds `Subject::of(p)` from the current Profile list; `TrustEffect::StorePin.server` is documented as "The server the pin was presented by").
- Repro: a Profile with no pin on `vpn.example.com`; click Connect (the probe is held at the fake Helper); edit the server to `other.example.com` in Settings and Save; release the probe, which replies with the pin P of `vpn.example.com`. Result: the dialog reads `Work · other.example.com` with P. `Trust` makes the `Pin` job's CAS pass (it checks server == the current server) and stores P for `other.example.com`. The next `Connect` goes to `other.example.com` with `--servercert=P`.
- Impact: the first-use dialog pairs a host with a key that host never presented. The user's judgment (Known limit 1) is the only control, and the claim that it is "for the server it was presented by" (plan G2 row, `StorePin.server` doc) is false. It fails closed later: the next connect gets a mismatch alert, not a silent accept.
- Fixed: the probe result carries the probed `ServerUrl`. `ProbePin` is refused (or shows `PinNotSaved`) when the Profile's current server differs, and `StorePin.server` is the probed server. Add a permanent test for this cell; T48 covers only an edit after the dialog opens.
- Class: a trust decision is bound to a snapshot other than the one verified.

| shape | result |
| --- | --- |
| server edited in Settings while the probe is in flight, then Trust | **bypass**: P of the old host stored for the new host, Connect sent |
| server edited after the dialog opened (T48) | refused, `PinNotSaved` |
| Profile deleted after the dialog opened (T48) | refused |
| pin set by another path while asking (T24 `Changed`) | refused |
| mismatch `Exited` and then Details → `Trust New Key`: subject taken from the current Profile at `Exited` time (same mechanism, by reading) | same class, not run separately |

Probe (`needs permanent test`), added to a copy of `crates/agent/tests/trust_flow.rs`:
```rust
let (mut h, ids) = harness(&[("Work", "alice", None)]); let work = ids[0];
h.handle(UiMsg::Menu("settings".into())); settle(&mut h);
h.handle(UiMsg::Settings(SettingsMsg::Select(work))); settle(&mut h);
h.fake.hold(); h.fake.script(Script::Reply(Reply::Fingerprint { pin: fp(P) }));
h.click(work);
match h.ctl().settings_form().unwrap().server { Text::Edit(s) => *s = "other.example.com".into(), _ => panic!() }
h.handle(UiMsg::Settings(SettingsMsg::Save)); h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
h.fake.release(); h.pump_until(|m| matches!(m, UiMsg::ProbeDone(..)));
// observed: view = FirstUse { text: "Work · other.example.com", pin: P }
h.trust(TrustMsg::Trust); h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
// observed: stored server https://other.example.com, pin Some(P); Connect pins [Some(P)]
// fixed: no dialog (or PinNotSaved), nothing stored, no Connect
```

### F2 — Guard 2 keys: Ctrl+Return / Cmd+Return on a focused trust button trusts

- `crates/agent/src/ui/trust_view.rs:34-38`: `consume_key(Modifiers::NONE, Key::Enter)` consumes only Return without modifiers, plus Shift and Alt, which `matches_logically` ignores. Return with Ctrl or Command is left in the input, and egui's focused-button keyboard click fires `Trust` / `TrustNewKey`.
- Spec §4c and §8b Guard 2: "Return and Escape both choose Cancel… trusting needs a deliberate click or Tab then Space". Ctrl+Return is a Return press that trusts.
- This is a fail-open default at `trust_view.rs:36`: a modifier set the allow-list didn't list falls through to the button. Fixed: consume every pressed `Key::Enter` / `Key::Escape` event whatever its modifiers (or the view ignores keyboard activation except Space), with a table test over the modifier sets below.
- Class: key shortcut variants of the default action.

| shape (egui_kittest, Trust button focused) | result |
| --- | --- |
| Return | Cancel |
| Shift+Return | Cancel |
| Alt+Return | Cancel |
| Ctrl+Return | **Trust** |
| Command+Return | **Trust** |
| Replace view, ticked, Ctrl/Command+Return on `Trust New Key` | **TrustNewKey** |
| Ctrl/Command+Return, nothing focused | nothing |
| Ctrl/Command+Escape, focused | nothing (no Cancel; not a bypass) |

Probe (`needs permanent test`), in `crates/agent/tests/`:
```rust
let mut h = /* Harness over trust_view::draw, TrustView::FirstUse */;
h.get_by_label("Trust and Connect").focus(); h.run();
h.key_press_modifiers(Modifiers::CTRL, Key::Enter); h.run();
assert_eq!(h.state().sent, vec![TrustMsg::Cancel]); // observed: [Trust]
```

## Probes (new, or different from the impl log)

| probe | result |
| --- | --- |
| decode `ProbeFingerprint` siblings: type with a trailing space or a homoglyph → `UnknownCommand`; profile null/array/string, flag-shaped username/auth_group, URL with a space+flag, userinfo `good@evil`, `file://`, timeout -1 or a string, nested `options.secret`, extra `cookie`, `secret:null` → `Malformed` | pass |
| probe with stored pin = `PROBE_PIN`: argv has exactly one `--servercert=PROBE_PIN`, no stdin flag, `--printcookie` absent | pass |
| latch: PrintCookie stderr TLS line then mismatch (n=1, n=2, with banner between, CR endings), hint+suggestion after TLS | ignored (pass) |
| latch: a cookie run (Plain) stderr parser is not latched by the stdout TLS line | mismatch yields (Known limit 5, as documented) |
| latch: PrintCookie stderr TLS(A), `302`, then a real mismatch from a redirected host B | suppressed: no `CertMismatch`, so no loud alert (note N1) |
| existing guard tests run as evidence: `-E test(/probe\|tls_latch\|pinned_profile\|trust\|keys_cancel\|replace_needs\|connect_frame\|no_fingerprint\|NoFingerprint\|pin_job\|fingerprint/)`, including hostile `probe_hostile_shapes`, `other_uid_probe_is_peer_rejected`, `ten_probes_on_ten_connections`, `connect_disconnect_status_during_probe`, `shutdown_during_probe` | 64 passed |
| logs: probe/pin/trust events carry profile_id, pid, outcome kind; `Fingerprint` Debug redacted | pass (reading + `trust_logs_carry_ids_only`) |
| Request::Connect constructions in agent src | only `connect_frame` (PinnedProfile) — Known limit 14 holds |

## Checks h, i, k

- h: `make security` passed (exit 0). The probe has no secret field, its argv has no stdin flag, stdin is closed unwritten, and the child is SIGKILLed and reaped. The peer check is unchanged (T33). No secret reaches a log.
- i: the claims-scan lines for this surface: the plan G2 row ("for the server it was presented by… a race with Settings or an edited Profile") and the `StorePin.server` doc are broken by F1. The §4c/§8b "Return… choose Cancel" claim is broken by F2. Every other line is cleared as the impl log says.
- k: both findings are on a security guard (G2), so they are full severity.

## Notes (non-blocking)

- N1 _defer_ (016): the TLS latch is per stream for the whole run, so a real mismatch after an HTTP redirect to another host is suppressed. This fails closed (no tunnel) but loses the loud alert. It is a sibling of Known limit 6; add it as a Known limit and verify against ocserv in 016.
- N2 _accept_: a probe holds the slot up to 20 s even if its requesting connection closes (same-uid only; bounded).

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `make x CMD="cargo nextest run -p ocui-core --test zz_rev013_parser -p agent --test zz_rev013_keys --test zz_rev013_race --no-capture"` (temporary probes, deleted) | 0 |
| `make x CMD="cargo nextest run -p ocui-core --test zz_rev013_decode --no-capture"` (temporary, deleted) | 0 |
| `make x CMD="cargo nextest run -p agent --test zz_rev013_keys --no-capture"` (temporary, deleted) | 0 |
| `make x CMD="cargo nextest run -p ocui-core -p helper -p agent -E 'test(/probe\|tls_latch\|…/)'"` | 0 |
| `make security` | 0 |
| `node scripts/claims-scan.mjs` | 0 |
