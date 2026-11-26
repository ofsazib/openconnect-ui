# 013 — review, round 1, plan

verdict: FAIL
mode: plan
pass_sha: 3007e2a2c40c282f0759aa5b345d81c6e166665c

Plan review of `013-log-plan.md` (commit 3007e2a). Read: task doc, plan, spec §Vocabulary / §F6 /
§Non-functional, tech spec §3, app.md _Privileged helper and IPC_, architecture.md _Boundaries_,
general.md _Claims and guards_ and _Test checklist_, 012's task doc (for R7). No source, tests,
`make` targets or probes (plan mode). 4.0 reuse check, new tests, `test-related`: N/A — plan mode.

## Rulings

| # | judgement |
| --- | --- |
| R1 TLS latch | accept — server text cannot precede the TLS handshake; the task's "before" reading would drop the real mismatch line. D1/D2 exact. Limits 4–6 stated. |
| R2 checkbox as second confirmation | accept — meets §2 and §4c; D3 exact. |
| R3 slot rules (`Busy`, `NotConnected`, `Idle`) | accept the Helper rows; see F3 (Agent consumers of `Busy` not listed). |
| R4 `ProbeFailure` closed list | accept. |
| R5 exit table by stored pin | accept the rows; see F2 (alert state missing from `TrustState`). |
| R6 `GiveUpReason::NoFingerprint` | accept — §1 "pass `--servercert` from then on" and §3 excludes a system-CA-only mode, so a pinless reconnect must not run. It is new behaviour beyond §2: needs a §2/§6 line (F5), and is better delivered as part of F1's single boundary check. |
| R7 012 not merged | accept — but the hand-off has no doc fix in 012's task doc (F6). |

## Findings (most severe first)

### F1 — "every `Connect` carries a pin" is enforced per caller, not at the one place that sends `Connect` (items 1, 6)

- Where: plan _Architecture_ agent `ui/controller.rs` `connect` (`route`), `runtime/reconnect.rs` (R6), Known limit 7 (012), _Siblings_.
- What: §1 ("pass `--servercert` from then on") and §3 (no system-CA-only mode) make "no Tunnel without a stored pin" the rule, but the plan checks it at two callers (`route` in `Controller::connect`, R6 in `attempt_task`) and hands a third (012's dialog connect) to a future task. That is a per-case guard, not by construction (general.md _Guards_ rule 1, rule 5): any caller that reaches `connect_task` with a pinless Profile (012, a future path, a stale list) connects on the system CA check only.
- A sibling the plan misses: Settings Save as a writer of `server_fingerprint` racing `Job::Pin`. T49 covers only the order "`Pinned` reaches the form, then Save". The order "Trust → `Job::Pin` queued → user Saves the Settings form before `Pinned` arrives" runs Pin then Save(form fingerprint `None`) on the worker: the pin is silently wiped, and the continue-connect (`Connect(p)` after `Pinned`) reads a Profile with no pin if `connect_task` re-reads the store (the plan says "the connect reads the saved Profile").
- Fixed looks like: one boundary check where the Agent builds the `Connect` frame (e.g. `connect_task` / attempt take a type that only exists for a Profile with `server_fingerprint = Some`, or refuse with a named outcome before any Keychain read), so R6 and 012 fall out of it; Settings Save never writes `server_fingerprint` except through `Clear` (the worker keeps the stored pin unless the form's Clear flag is set), with a test row for the Pin-then-Save order; a test row that `connect_task` with a pinless Profile sends no frame and reads no secret.
- Class: a security rule enforced at call sites instead of at the one sink.

| shape | result in plan |
| --- | --- |
| user connect, no pin (`Controller::connect`) | covered (`route`, T38) |
| 010 reconnect, no pin | covered (R6, T50) |
| 012 dialog connect, no pin | not covered (Known limit 7) |
| `Job::Pin` then Settings Save with stale form | not covered, no row |
| continue-connect after `Pinned` reading a store wiped by that Save | not covered, no row |
| a future caller of `connect_task` | not covered (no sink check) |

### F2 — `TrustState` has no state for the open mismatch alert (items 1, 2)

- Where: plan _Architecture_ core 5, `trust_model` table rows "`Idle` | `on_state(Exited …)` … | `Idle` (the alert is modal) | `Alert{p, name}`" and "`Idle` | `on_alert(ShowDetails)` for the alerted `p` | `Details{stored S, presented P…}`".
- What: `Idle` carries no fields and `on_alert(choice)` takes no id, so `S`, `P`, `p`, name and host must live in a field outside the closed `TrustState` list. The table does not say what `on_alert(ShowDetails)` does in `Idle` with no alert pending, `busy()` is `false` while the alert is up, and T15's "(state × input)" sweep can't enumerate a hidden field.
- Fixed looks like: `TrustState::Alerting { id, name, host, stored, presented }` (entered by the mismatch row, `busy()` true); `on_alert(Cancel)` → `Idle`, `on_alert(ShowDetails)` → `Details` only from `Alerting`; `on_alert` in any other state → no effect (T15 row); `Exited{Cert…}` while `Alerting` → dropped like the other non-`Idle` states.
- Class: a guard's state machine with state kept outside its closed state list.

| shape | result in plan |
| --- | --- |
| `ShowDetails` after a real alert | Details (data source unstated) |
| `ShowDetails` with no alert pending | unstated |
| second `Exited{CertMismatch}` for another Profile while the alert is open | state `Idle` → would be processed, not dropped |
| `busy()` during the alert | `false` (Profile items not frozen) |
| `Cancel` from the alert | `Idle` (ok) |

### F3 — new `TunnelError::Busy` has no row in the Agent's existing refusal consumers (item 2)

- Where: plan core 3 (`TunnelError::Busy`), agent `runtime/probe.rs` table (has `Busy` → `Failed`); `connect_task` and `attempt_task` tables not mentioned.
- What: `Busy` is a new kind that a `Connect` can now get (R3). The plan states what the probe path yields for it, but not what the user-connect outcome table, the Reconnect policy's `attempt_task` outcome table or the menu notice yield (retry? give up? which notice?). An unlisted kind's outcome is unstated.
- Fixed looks like: a row in each of those tables (`Refused{Busy}` → the outcome and notice), and a test row for each (a fake Helper answering `Busy` to `Connect` and to a reconnect attempt).
- Class: closed list widened without updating each consumer.

| shape | result in plan |
| --- | --- |
| `ProbeFingerprint` → `Busy` | `Ended(Failed)` (T35) |
| user `Connect` → `Busy` | unstated |
| reconnect attempt `Connect` → `Busy` | unstated |
| menu notice for `Busy` | unstated |
| `kind()` label for logs | T09 |

### F4 — [wording] architecture.md tunnel phase list misses `Probing` (item 7; self-review item 7 marked pass)

- `docs/01-technical-specs/01-architecture/architecture.md:23`: old `  tunnel        the Helper's Tunnel state machine (Idle → Starting → Running → Stopping → Exited/Idle), pure` → new `  tunnel        the Helper's Tunnel state machine (Idle → Starting → Running → Stopping → Exited/Idle; Idle/Exited → Probing → Idle for a fingerprint probe), pure`. Add it as row D20.

| site | in Doc fixes |
| --- | --- |
| app.md:109 | D7 |
| README.md:4 | D8 |
| tech spec :24 ("e.g.") | D19 |
| architecture.md:23 | missing |
| task doc §2 (R6) | missing (F5) |

### F5 — [wording] R6 adds behaviour with no §2 scope line or AC (item 7)

- Task doc §2, append after the `Settings (011)` bullet: new `- Reconnect (010) of a Profile with no stored pin: nothing is sent and the Reconnect policy gives up with \`NoFingerprint\` (\`no server fingerprint stored\`).`
- Task doc §6, append: new `- A reconnect of a Profile with no stored pin sends no \`Connect\`, reads no secret and gives up with \`NoFingerprint\` (FR-CERT-001).`
- Plan R6 row: old `| D5 |` → new `| D5, D6, D21, D22 |` (D21/D22 = the two lines above).

### F6 — [wording] R7 hand-off to 012 has no doc fix (item 7)

- `docs/03-backlog/tasks/p01-mvp/012-password-prompt-when-none-is-stored-or-authentication-fails.md` §9b (after line 119), append: new `- 013 (if merged first): the dialog connect goes through \`Controller::connect\` (\`trust_model::route\`), so a Profile with no \`server_fingerprint\` runs \`ProbeFingerprint\` and the trust dialog before the password is read (013 §8, Known limit 7).`

## Notes (non-blocking)

- accept: T29 sits in `helper/src/tunnel/tests.rs` while P1 says "from 10 connections"; general.md _Concurrency_ wants separate connections — say in the row that the 10 calls use 10 real socket connections (or add the barrier variant to `tests/hostile.rs` / `tunnel_e2e.rs`).
- accept: the user can't cancel a running probe (`Disconnect` → `NotConnected`) for up to 20 s; add it as a Known limit.
- accept: D9–D18 (code docstrings) give the gist, not exact text; fine for text the implementer writes in the build.
- accept: self-review items 2 and 7 marked pass; F2/F3 and F4–F6 show they don't hold.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git rev-parse HEAD` | 0 |
| `git status --short` | 0 |
| `grep -n` over docs (spec, architecture.md, app.md, README.md, 012 task doc) | 0 |
