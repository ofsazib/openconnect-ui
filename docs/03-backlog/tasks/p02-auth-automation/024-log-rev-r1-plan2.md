verdict: FAIL
mode: plan
pass_sha: 046eec0

# 024 — plan review re-check (round 1, plan 2)

Scope: F1–F4 (plan fix PF1–PF5, a2770fd), wording F5–F7 (4283c42), N2–N4 as folded in. Read:
`024-log-plan.md` at 046eec0 (the _Plan fix_ section in full, plus the lines 4283c42 / a2770fd
changed), `crates/agent/Cargo.toml` and the workspace `Cargo.toml` (dependency tables only), and
app.md _Workspace_. No source code, tests or probes (plan mode). The orchestrator has not yet
applied the task doc doc fixes (DF1–DF4, DF20); they are its job at the agreed step and not a
finding here.

## Re-check

| item            | result                                                                                                                                                                                                                                                                                                                                                                                                        |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 → PF1        | fixed. A closed action × `frozen_by` table (5 kinds) with an outcome per cell; the code dialog freezes nothing, so P5 → `Disconnect(a)`, which matches §2; T11a–T11j cover each cell kind, including the siblings from F1's table (password prompt, trust flow + Attempting, sign-in + pending click). The claim about `set_prompt_open` is the implementer's, read from source; the normal review checks it. |
| F2 → PF2        | fixed. Literal `with_default_menu(false)`, a `syn` visit with four red source strings, Known limit 9, and the §11 QA line for ⌘Q, ⌘H and ⌥⌘H. A wording issue on the dependency line: G2.                                                                                                                                                                                                                     |
| F3 → PF3        | fixed. A pure `map_error` over a closed `Call` × variant table with a `_ => Unavailable` default; T31 builds the default-arm rows from the crate's own variants (all constructible: `#[non_exhaustive]` sits on the enum only); the unregister failure outcome is stated (Known limit 11, T32).                                                                                                               |
| F4 → PF4        | partly fixed. `allowed(op)` is shared by the view and the handler, and T19 has the op × state rows. A new contradiction about `Tried`: G1.                                                                                                                                                                                                                                                                    |
| F5              | applied (Known limits 2 and 4 read as given).                                                                                                                                                                                                                                                                                                                                                                 |
| F6 → DF20 / PF5 | exact text given; it extends my F6 text with the code-dialog clause and the frozen-item list, which agree with PF1's table.                                                                                                                                                                                                                                                                                   |
| F7              | applied (D2 reads "Ruled in plan review r1"; self-review row 9 updated).                                                                                                                                                                                                                                                                                                                                      |
| N2 / N3 / N4    | folded in: Known limit 8 sentence; Known limit 10 + `Forward Delete` / `⌦` + a T2 row; "while recording" in D3 and Known limit 5.                                                                                                                                                                                                                                                                             |
| stale text      | the body rows P5, P14, G5 and T19 still hold the old text. The _Plan fix_ intro says "the row below wins", so this is accepted.                                                                                                                                                                                                                                                                               |

## Findings

### G1 — PF4's `Save` rule contradicts T19's `Tried(other, _) → ignored`

`024-log-plan.md` l.457–464 (PF4): `Save` needs "… recording on, and `s` equal to the last tried
shortcut". "A refused `Tried(s, Ok)` while recording → `[]`. Recording ends, and the message is the
section's read-only error … (the only state that can refuse `Save` while recording …)". But a `Tried`
for a shortcut other than the last one tried, arriving while recording on a writable file, also fails
`allowed(Save)`. Under PF4 it would end recording with the false message "settings unreadable". T19
(l.178) says `Tried(other,_) → ignored` (recording goes on). No PF4 row covers the mismatch.
Fixed looks like: in PF4, replace the `Save` bullet and the "A refused `Tried(s, Ok)` while recording"
sentence with:
`- A Tried(s, _) for an s that is not the last tried shortcut, or that arrives while not recording → [], state unchanged (T19's "Tried(other,_) → ignored").`
`- Save (applying Tried(s, Ok) for the last tried s while recording) needs a snapshot, the file writable and no own job in flight. Refused → [], recording ends, and the message is the section's read-only error (022's settings_unreadable text).`
Add a row to PF4's table: `Tried(other, Ok)` | recording, writable, `other` ≠ last tried | `[]`, still recording, message unchanged, no `App(SetHotkey)`.
Class: one shared predicate that gives two different refusals the same outcome.

| shape                                                                     | result                                                          |
| ------------------------------------------------------------------------- | --------------------------------------------------------------- |
| `Tried(other, Ok)` while recording, writable                              | PF4: ends with the read-only text; T19: ignored (contradiction) |
| `Tried(other, Err)` while recording                                       | T19 ignored; PF4 silent (`Err` isn't `Save`)                    |
| `Tried(s, Ok)` after the snapshot turned read-only                        | PF4 row: ends, read-only text (consistent)                      |
| `Tried(s, Ok)` when not recording                                         | PF4 row: `[]` (consistent)                                      |
| `Tried(s, Ok)` with no snapshot (window opened before the first snapshot) | `Record` needs a snapshot, so this can't happen; not stated     |

### G2 — [wording] DF22 puts the `syn` version in the member crate, against app.md _Workspace_

app.md l.192: "shared versions in `[workspace.dependencies]` and members take them with
`dep = { workspace = true }`". Every agent dev-dependency (`crates/agent/Cargo.toml` l.64–75) uses
`.workspace = true`, and `proptest` follows the same pattern (`Cargo.toml` l.52, `crates/core` l.46).
`024-log-plan.md` DF22 row, new text, old:
`` `syn = { version = "2", default-features = false, features = ["full", "parsing", "visit"] }` with the comment `# tests/build_config.rs: parses platform/macos.rs (task 024 T30).` ``
→ new:
`` workspace `Cargo.toml` `[workspace.dependencies]`: `syn = { version = "2", default-features = false, features = ["full", "parsing", "visit"] }`; `crates/agent/Cargo.toml` `[dev-dependencies]`: `syn.workspace = true` with the comment `# tests/build_config.rs: parses platform/macos.rs (task 024 T30).` ``
In the DF22 row's file column, `crates/agent/Cargo.toml [dev-dependencies]` → `Cargo.toml [workspace.dependencies] + crates/agent/Cargo.toml [dev-dependencies]`.

## Non-blocking notes

- N5 accept: PF2's chain check requires `with_default_menu(false)` in the receiver chain of the
  returned `.build()`. winit 0.30's builder methods and `build` take `&mut self`, so a chain works;
  step 7 must write it as one chain (not separate `builder.x();` statements), or T30 fails on the
  real code. The plan already says step 7 changes to match.

## Commands run

| command                                                                           | exit |
| --------------------------------------------------------------------------------- | ---- |
| `git status --short; git log --oneline -5; git fetch origin`                      | 0    |
| `git diff --stat aeeae54 HEAD`; `git diff aeeae54 HEAD -- <task doc>` (empty)     | 0    |
| `sed`/`grep` over `024-log-plan.md` (Plan fix, Known limits, stale-text search)   | 0    |
| `grep` over `Cargo.toml`, `crates/*/Cargo.toml` (syn, proptest, dev-dependencies) | 0    |
