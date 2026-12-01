verdict: FAIL
mode: plan
pass_sha: 4e321cf

# 007 — plan review, round 1

Scope: task doc, `007-log-plan.md` (4e321cf), spec_refs (§Architecture, §F1, §F6, §F7, tech §3),
`fr_refs` rows (FR-MENU-001, FR-CERT-001), `general.md` → _Claims and guards_ / _Guards_.
Plan mode: no code, tests, `make` or probes. Full gate not run, by policy. The openconnect v9.21
facts the plan relies on were checked against the upstream source (`main.c`, `gnutls.c`,
`openssl.c` at tag `v9.21`, fetched read-only to /tmp and then deleted). The argv flag check
(`--non-inter`) was one grep of `crates/core/src/openconnect/args.rs`.

## Ruling R1 (departs from task §2): accepted

Checked against v9.21: `Server certificate verify failed: %s` is `vpn_progress(PRG_INFO)`
(gnutls.c:2216, openssl.c:1562/1714). `write_progress` (main.c:2556) sends level != 0 to
**stdout**. `To trust this server in future…` and `    --servercert %s` are two back-to-back
`fprintf(stderr)` calls (main.c:2625-2626). Each one is its own `write()` to the same pipe, so
they arrive in order. 005's argv has `--non-inter` (args.rs:8/191), so `validate_peer_cert`
returns at main.c:2628 and no `Enter 'yes'…` prompt without a newline follows. The mismatch
path returns at main.c:2615 before the hint, so P3 and P4 can't both fire for one certificate.
Anchoring on the stderr pair is correct. A cross-pipe anchor on the stdout line would race.
The plan's fact table matches the source, line for line.

## Checklist

| item                              | result                                                                                                                                                                                                      |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | pass with finding 1: G1 to G3 have an invariant, a threat line, an allow-list and a refusing default. G1's allow-list ignores the stream it is on (F1).                                                     |
| 2 Kinds                           | FAIL (F1): the input kind "stream" (stdout / stderr), which the plan's own fact table names, is not part of the classification.                                                                             |
| 3 Locks                           | N/A: no DB or lock. The actor is the single owner. tokio `broadcast` / `mpsc` only, and the actor's `select!` always polls `signals`, so a drain can't wait on it forever.                                  |
| 4 AC → test rows                  | pass: AC1-AC8, §8 (6), §8b (3 guards, every listed shape), §9b (4), §13 (9 lines) each have a row with red/green assertions. Helper command set (malformed, oversize, version, peer): T36.                  |
| 5 Known limits                    | pass with wording (F2): limits 1-8 are stated. Limit 3 doesn't name the pin case.                                                                                                                           |
| 6 Siblings                        | pass: the `Fingerprint` serde addition was checked against 001's profile path (options.rs has no serde impl, so nothing conflicts).                                                                         |
| 7 Doc fixes                       | FAIL, wording (F2): R4, R5 and R8, the R9 effect on AC6/§8b/§13-5, and P5's `Login failed.` have no task-doc row. The plan's header ("each has a _Doc fixes_ row") and Self-review item 7 (pass) are wrong. |
| 8 Outbound order                  | N/A: no outbound call or job; the spawn is 006's.                                                                                                                                                           |
| 9 Stale text                      | pass.                                                                                                                                                                                                       |

## Findings

### F1 (medium, security_sensitive): the parser accepts every shape on both pipes, so gateway text on stderr can fake `Connected`

- Where: plan `Pieces` (drains, one `OutputParser` per stream), the parser shape table (P1-P6),
  G1, and Known limit 3.
- What's wrong: per the plan's own v9.21 table, `Configured as` / `Connected as` are only ever
  on stdout (PRG_INFO). P2-P6 are only ever on stderr. openconnect prints the gateway's form
  `banner`, `error` and `message` to **stderr**, verbatim and possibly multi-line
  (main.c:2838-2845, `fprintf(stderr, "%s\n", …)`). A banner holding the line
  `Configured as 1.2.3.4, …` arrives in `Running` (the password is written before the auth
  forms), so R5 doesn't stop it. It moves the wire state to `Connected { 1.2.3.4 }` while auth
  is still running. G1's threat line says it protects against "gateway / MITM text faking a
  state". A by-construction narrowing (Guards rule 1) is available and the plan skips it.
  Known limit 3 is therefore wider than it needs to be.
- Fixed looks like:
  - `Parser::new(Stream)` with a closed table per stream: stdout → {P1}, stderr → {P2-P6}. A
    shape on the other stream returns `None` and is counted.
  - T02 / T04 rows: each P-shape fed on the wrong stream → `None`, counter +1.
  - An actor-level row (T23 or T29): the fake prints `Configured as 10.0.0.9, …` on **stderr**
    → no `Connected` event, the state stays `Connecting`.
  - Known limit 3 narrowed to stderr / P2-P6 (see F2 for the text).
  - A Doc fixes row for task §2: "P1 is matched on stdout only, P2-P6 on stderr only".
- Class: the classifier ignores an input dimension the source fixes (the pipe).

| shape                                                                     | result under the plan                                                             |
| ------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| form `banner` on stderr: `Configured as 1.2.3.4, with SSL`                | accepted → fake `Connected` (fixed by F1)                                         |
| form `message` on stderr: `Connected as 10.0.0.1, using SSL`              | accepted → fake `Connected` (fixed by F1)                                         |
| form `error` with `\n`: `x\nConfigured as ::1, …`                         | accepted → fake `Connected` (fixed by F1)                                         |
| form `error` with `\n` making the R1 pair with a valid gateway-chosen pin | `CertUntrusted{gateway pin}`: still possible after F1; must be Known limit 3 (F2) |
| form `error`: `Cookie was rejected by server; exiting.`                   | `CookieRejected`: still possible after F1; Known limit 3                          |
| stdout PRG_INFO `Server certificate verify failed: <reason>`              | no P-shape, counted (ok)                                                          |

### F2 [wording]: Doc fixes miss rulings R4, R5, R8, the R9 effect, P5's `Login failed.`, and Known limit 3's pin case

Rows to add to the plan's _Doc fixes_ (task doc =
`docs/03-backlog/tasks/p01-mvp/007-parse-openconnect-output-into-connection-state-events.md`):

- **task doc:94-96 (AC4, R4).** Old: ``child exit after `AuthFailed` / `CertUntrusted` / `CertMismatch` / `CookieRejected` → `Exited` with that reason, otherwise `Exited { code_or_signal }`;`` → New: ``child exit after `AuthFailed` / `CertUntrusted` / `CertMismatch` / `CookieRejected` → `Exited` with the first such reason of that run (a later one is ignored and counted), otherwise `Exited { code_or_signal }`; a `Disconnect` or Helper shutdown ends in `Idle` whatever reason was recorded;``
- **task doc:109 (§8, R5).** Old: ``- `Configured as` before any auth (shouldn't happen) → applied only in `Connecting`.`` → New: ``- Signals apply only once openconnect is running and its password is written (wire `Connecting` or `Connected`); before that, while `Disconnecting`, `Idle` or `Exited`, they are ignored and counted. A line printed before the password write is processed just after it (Known limit 7).``
- **task doc:128-129 (§8b Guard 1).** Old: ``a banner line `Configured as 1.2.3.4` arriving before auth (ignored outside `Connecting`),`` → New: ``a line `Configured as 1.2.3.4` on stderr, where the gateway's form banner, error and message go (ignored: P1 is matched on stdout only), the same line outside `Connecting` / `Connected` (ignored),``
- **task doc:133-134 (§8b Guard 2, R8 / R9).** Old: ``a subscriber that never reads (dropped at 64); a subscriber sending a command after `Subscribe` (connection closed, `Malformed`).`` → New: ``a subscriber more than 64 events behind in the Helper's queue (`Lagged`, closed) or whose socket stays full past the read timeout (closed, no reply); a subscriber sending a frame after `Subscribe` (a decoded command → `Malformed`, an undecodable frame → its decode code, e.g. `UnknownCommand` / `FrameTooLarge`; then closed).``
- **task doc:100-101 (AC6, R9 / R13).** Old: ``a subscriber that stops reading is dropped with `Lagged` after 64 queued events and never blocks`` → New: ``a subscriber more than 64 events behind in the Helper's queue is dropped with `Lagged`, one whose socket stays full past the read timeout is closed, and neither blocks``
- **task doc:179-180 (§13-5).** Old: ``given a non-reading subscriber, then after 64 events it gets `Lagged` and the others still receive every event.`` → New: ``given a subscriber that stops reading and resumes, then it gets a prefix of the events in order and `Lagged`; given one that never reads, then it is closed after the read timeout; in both cases the others still receive every event.``
- **task doc:183-184 (§13-7, R8).** Old: ``followed by a command, then `OutOfOrder` / `Malformed` / closed.`` → New: ``followed by a command or an undecodable frame, then `OutOfOrder` / `Malformed` / `Malformed` or the frame's decode code, and closed.``
- **task doc:37 (§2, P5).** Old: ``- `Login failed`, `Failed to complete authentication` → `AuthFailed`;`` → New: ``- exactly `Login failed`, `Login failed.` or `Failed to complete authentication` (stderr) → `AuthFailed`;``
- **plan _Known limits_ 3 (and so the §8 row "add items 3-8").** Replace the item with: `3. Text the gateway controls that openconnect prints verbatim on stderr (form banner, error, message; it may hold newlines) and that is exactly a P2-P6 shape with a valid field is taken as openconnect's own. The wire reason can then be wrong, including \`CertUntrusted\` with a gateway-chosen pin, so 013 shows a captured pin as unverified. P1 is matched on stdout only (F1). The Helper takes no action on any Signal other than updating the reported state.`
- **plan line 25.** Old: `Each is a choice the task doc leaves open or words differently; each has a _Doc fixes_ row.` → New: `Each is a choice the task doc leaves open or words differently; R1-R5 and R7-R13 have a _Doc fixes_ row (R6 matches §2 as written).`
- **plan _Self-review_ item 7.** It said pass while R4, R5 and R8 had no row. Recheck it after these rows are added.

## Notes (non-blocking)

- accept: the Doc fixes rows for code docstrings (`ipc/tunnel.rs:30-38`, `tunnel.rs:1-8`,
  `connection.rs:12-16`) give intent, not exact text. They are rewritten with the code and
  checked through the claims scan in the build review.
- accept: R10's `DRAIN_GRACE` (1 s) is a wait. It is bounded and tested (T24), and Known limit 6
  states its edge.
- accept: R9's write deadline reuses `read_timeout` (5 s). T35 covers it.

## Commands run

| command                                                                                                                           | exit |
| --------------------------------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                                                | 0    |
| `git log --oneline -1 4e321cf`                                                                                                    | 0    |
| `git status --short`                                                                                                              | 0    |
| `git diff origin/dev...HEAD --stat`                                                                                               | 0    |
| `curl -sfL gitlab.com/openconnect/openconnect/-/raw/v9.21/{main,gnutls,openssl}.c` (to /tmp, then deleted)                        | 0    |
| `grep` of the v9.21 message strings; `grep` of `crates/core/src/openconnect/` (`--non-inter`) and `crates/` (`Fingerprint` serde) | 0    |
