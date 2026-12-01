verdict: FAIL
mode: security
pass_sha: 8bf7f2ffd5cce635ed2c590b70fac3ae4ec017c5

# 037 — review round 1, security pass

Scope: the security surface only (reviewer-rare.md → _Security pass_): D1's changed control-socket signature guard (G3), the `Activate` boundary (G2), the hand-over client (G4), the `agent.lock` flock (G1, `platform/instance.rs`), `ensure_private_dir`'s new `AlreadyExists` path, the `kAEReopenApplication` handler (`platform/reopen.rs`, ADR 0016). Checks h, i, k and step 4b probes. 4.0–4.2 and checks a–g are left to the parallel normal review. The full gate was not run, by policy; run level quick, so no test-related, no preflight, no baseline.

## 4.0 / tests

- 4.0 reuse check: not run (security pass skips 4.1–4.2; the normal review owns them).
- New tests: not rerun here (normal review). Probes below ran as temporary tests and scripts, deleted afterwards.

## Findings

### F1 — G2 `Activate` boundary: fail-open default in `ActivateTarget`'s derived `Deserialize` at `crates/core/src/control/mod.rs:230` (map forms of `what` pass)

- What's wrong: G2's invariant (plan _Guards_) is "an `Activate` frame is exactly `{"type":"Activate","what":"Menu"|"Settings"}`", allow-list "the two shapes above", anything else `Malformed`. serde's derived enum visitor also accepts the externally-tagged map form of a unit variant, so `what` as `{"Menu":null}`, `{"Settings":null}`, `{"Menu":{}}` and `{"Settings":{}}` decode to `Activate { Menu | Settings }` and are forwarded and answered `Activated {}` by a running Agent. The line that let them through is the derive's default (no allow-list entry matched; the guard did not recognise the shape), so this is a fail-open default, not a too-wide entry.
- Impact: no new capability (the value is still one of the two targets), but the guard's stated closed allow-list and its absolute claim ("exactly") are broken by a probe (check i / check k: security guard bypass on a `security_sensitive` task).
- Reproduced: `decode_request(br#"{"type":"Activate","what":{"Menu":null}}"#)` → `Ok(Activate { what: Menu })`; over a real `agent` (dev build, temp HOME) socket: Hello, then that frame → `{"type":"Activated"}` and the log line `control_command command="activate" what="menu"` + `activate what="menu" outcome="shown"`.
- Fixed looks like: `ActivateTarget` deserializes only from a JSON string `"Menu"` / `"Settings"` (e.g. a string visitor or `try_from = "String"`, checked against the schema test's serde-attribute allow-list T-SC3), and the four map shapes become permanent `Malformed` rows in `control::tests::activate_shapes` (plus one socket row in `activate_bad_shapes_over_the_socket`). Or, if the orchestrator prefers, the G2 invariant and allow-list are reworded to say the derive's map form is also accepted — but then it is not the closed allow-list the plan states.
- Class: closed unit-variant enum inside an internally tagged, `deny_unknown_fields` request decoded by serde's derive.
- needs permanent test (probe code):
  `for b in [r#"{"type":"Activate","what":{"Menu":null}}"#, r#"{"type":"Activate","what":{"Settings":null}}"#, r#"{"type":"Activate","what":{"Menu":{}}}"#, r#"{"type":"Activate","what":{"Settings":{}}}"#] { assert_eq!(decode_request(b.as_bytes()), Err(ControlError::Malformed), "{b}"); }`

| shape | result |
| --- | --- |
| `"what":{"Menu":null}` | Ok(Activate Menu) — bypass |
| `"what":{"Settings":null}` | Ok(Activate Settings) — bypass |
| `"what":{"Menu":{}}` | Ok(Activate Menu) — bypass |
| `"what":{"Menu":[]}` | Malformed |
| `"what":{"Menu":0}` | Malformed |
| `"what":{"Menu":null,"Settings":null}` | Malformed |
| `"what":{}` | Malformed |
| `"what":["Menu"]` (socket) | Malformed |
| `"what":"Menu "` (socket) | Malformed |
| `"what":"Menu\u0000"` | Malformed |
| sibling, 036 (pre-existing, not in this diff): `Connect` `"profile":{"Default":null}` | Ok(Connect Default) — same class |

The 036 `Target::Default` sibling is outside this diff; fix it in the same change or defer it with a named hardening task (orchestrator's call), but the class should be closed in one place.

## Probes (new or differing from the impl log)

| probe | result |
| --- | --- |
| G3 requirement semantics: ad-hoc signed test binaries with identifier X checked by `codesign -v -R=<requirement(TESTTEAM01) text>` for X ∈ {app, app.cli, app.helper, app.cli.x, appx, app-prefix, upper-case app, app.CLI, com.apple.ls} | all fail the full requirement (the anchor/OU binds both identifiers) |
| same, identifier clause only (`identifier "app" or identifier "app.cli"`) | only exact `dev.ofsazib.openconnect-ui` and `dev.ofsazib.openconnect-ui.cli` pass; prefix, suffix, case, `.helper` fail |
| same, hypothetical text without the parentheses | ad-hoc `.cli` would pass — the parentheses in `requirement()` are load-bearing; `control_verifier_uses_the_app_or_cli_requirement` pins the exact text (holds) |
| lock file a dangling symlink (O_CREAT + O_NOFOLLOW) | `Unavailable(open)`, target not created |
| lock file a FIFO | `Unavailable(lock)` in < 1 ms, no hang |
| lock file a hard link to a 0644 file outside the data dir | `Acquired`; the outside file's mode becomes 0600, content unchanged (same uid only; note N1) |
| lock file pre-existing 0666 with content | `Acquired`, mode 0600, content kept |
| data dir 0777 | `Acquired`, dir 0700 |
| second `acquire` in the same process | `Held` (flock per open file) |
| hand-over client vs server: zero length header / `u32::MAX` header / Hello with extra field / Hello with duplicate `version` / `Activated` before Hello / `Activated` with extra field / `"type":"activated"` / non-JSON body | `BadReply`, each < 1 ms |
| client vs drip-feed server (1 byte / 200 ms), budget 700 ms | `Timeout` at 705 ms |
| client vs truncated body then EOF | `Closed` |
| client vs server that pre-sends Hello + Activated without reading | `Ok` (same-uid holder; stated non-guard in §8b) |
| client: `agent.sock` a symlink to a live served socket | `Absent` (lstat, not followed) |
| client: expected uid 0 vs own server | `Peer` |
| real `agent` socket: Hello + Activate + Activate in one write | Hello, Activated, EOF; one forward only |
| real socket: Hello + Activate + List in one write | Hello, Activated, EOF; List not run |
| real socket: `"type":"activate"`, `Activated` as request | UnknownMessage |
| real socket: Activate before Hello / Hello v2 then Activate | HelloRequired / UnsupportedVersion |
| real socket: Activate with 70 KiB padding | FrameTooLarge, connection closed |
| real reopen Apple event (`'aevt'/'rapp'`, Swift `NSAppleEventDescriptor.sendEvent` to a running debug `agent`'s pid), with reply | handled (`activate what="menu" outcome="shown"`), reply `'aevt'\'ansr'{}`, process alive |
| same with `.noReply` (reply descriptor null case for the `&AnyObject` argument) | handled, no crash |
| `'zzzz'/'rapp'`, `'aevt'/'zzzz'` while the menu from the first reopen was open | errAETimeout (menu tracking holds the main thread); not distinguishable — registration for `'aevt'/'rapp'` only holds by construction and `event_codes_are_aevt_rapp` |
| `make security` | exit 0, all scanners passed |
| new log lines (`instance_*`, `handed_over`, `control_command command="activate"`, `control_activate_dropped`, `reopen_handler_unavailable`, `activate`) | kinds and ids only; no path or personal data |

## Checks h, i, k

- h: `make security` clean; no secret, Keychain item, argv or env touched; every `unsafe` block in `platform/reopen.rs` has a `SAFETY:` comment; no new dependency. Known limit 8 (Agent identity passes every control command in a team-id build) is stated and deferred by the orchestrator — not re-raised.
- i: claims walked: app.md:173 (signature rule, Activate), threat-model.md (Activate reachable by app-or-CLI identity), architecture.md:68 ("never written"), ADR 0016 ("only sends `UiMsg::Activate(Menu)`") — hold. The plan's G2 "exactly" claim is broken by F1.
- k: G2 and G3 are security guards (control socket boundary of a `security_sensitive` task); F1 is a normal finding, not `wording`, because the stated allow-list is enforced in code.

## Notes (non-blocking)

- N1 accept: `InstanceLock::acquire` `set_permissions(0600)` follows a hard link to a file elsewhere (probe above). Needs a same-uid writer in the 0700 data dir, which can already stop the Agent; no data change. No guard, lock, wait or secret weakened.
- N2 accept: the untracked `crates/agent/tests/zz_probe_037.rs` in the worktree is not this reviewer's (probably the parallel normal review's probe); left untouched.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin`; `git diff origin/dev...HEAD` (stat, security files) | 0 |
| `make x CMD="cargo nextest run -p agent --test zz_rev037_sec_probe --no-capture"` (temp probe, deleted) | 0 |
| `make x CMD="cargo nextest run -p ocui-core --test zz_rev037_probe --no-capture"` (temp probe, deleted) | 0 |
| `codesign -f -s - -i <id>` + `codesign -v -R=<requirement>` over 9 identifiers × 3 requirement texts | per row above |
| `target/debug/agent --perf-quit-after-secs N --test-mach-service <absent>` (temp HOME) + python3 socket client | 0 |
| swiftc reopen sender; `send <pid> aevt rapp [noreply]` and siblings | per row above |
| `make security` | 0 |
| `node scripts/claims-scan.mjs` | 0 |
