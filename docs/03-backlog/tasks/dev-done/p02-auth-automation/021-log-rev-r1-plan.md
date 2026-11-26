verdict: FAIL
mode: plan
pass_sha: 958584ceb9db2347dcc4841c1b22d1b69939c9af

# 021 — plan review, round 1

Read: task doc, `021-log-plan.md`, spec §F11 (interface spec line 75, line 42), FR-AUTO-001 row,
`general.md` → _Claims and guards_ / _Desktop_ checklist, `app.md` (`unsafe`, Lints, Workspace,
line 5 ADR rule), `decisions/README.md`, ADR 0005. Dependency source checked for D1's premise:
`objc2-service-management-0.3.2/src/generated/SMAppService.rs` lines 119, 195, 222, 267, 282:
`mainAppService`, `registerAndReturnError`, `unregisterAndReturnError`, `status`,
`openSystemSettingsLoginItems` are all `pub unsafe fn` — premise holds. Run level quick, plan
mode: no tests, probes, preflight or `test-related` run (by policy).

## Ruling on D1 (asked by the orchestrator)

- **`unsafe` itself: acceptable** under `app.md` _`unsafe`_ ("only where a safe API can't do it,
  as small as possible, each block with a `// SAFETY:` comment"): no safe binding exists in
  0.3.2, the rejected alternatives are sound, five one-call blocks is the smallest surface, and
  `undocumented_unsafe_blocks = "deny"` already enforces the SAFETY comments. PR flag planned.
- **ADR: required.** ADR 0005 states as an accepted consequence "no `unsafe` in the workspace"
  and rejected `egui_glow` _because_ "the workspace forbids" `unsafe`; `decisions/README.md` →
  _Rules_: "A change that goes against an accepted ADR includes a new ADR in the same change".
  `app.md:5` also asks an ADR for a new pattern. All three ADR criteria hold (surprising,
  real trade-off, hard to reverse once `unsafe` has a foothold). Finding 2 gives the text.
- **The relaxation as planned is not acceptable yet**: lowering the workspace lint to `deny`
  silently drops `forbid` on targets the plan doesn't list, and inside the agent library the
  "only in `platform/login_item.rs`" rule has no mechanism. Finding 1.

## Checklist

| #   | item                            | result                                                                                                                                                    |
| --- | ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Threat model and refusal shapes | FAIL — the `unsafe_code` lint boundary is a guard the plan changes and has no Guards row (finding 1). G1–G5 pass. §8b N/A holds (not security_sensitive). |
| 2   | Kinds                           | pass — status (0..=3 + `UnknownStatus`), error codes (3/6/11/12 + `Other`), jobs, view table closed with default.                                         |
| 3   | Locks                           | N/A — one `mpsc` channel, one worker thread, no lock.                                                                                                     |
| 4   | AC → test rows                  | pass — 6 ACs, 2 §8 items, 5 §13 lines, 2 §9b items each have a row with red/green assertions.                                                             |
| 5   | Known limits                    | pass — 7 limits; task doc §8 append handed to orchestrator.                                                                                               |
| 6   | Siblings                        | FAIL — the lint change's siblings (all compile targets) not listed (finding 1). Feature siblings pass.                                                    |
| 7   | Doc fixes                       | FAIL — ADR 0005 / new ADR / `adr_refs` missing; several rows without exact text (findings 2, 3).                                                          |
| 8   | Outbound order                  | N/A — no network call or job; OS calls each followed by a read-back (T3).                                                                                 |
| 9   | Stale text                      | pass.                                                                                                                                                     |

Self-review: items 1, 6 and 7 were marked pass and fail (the grep in item 7 used
`unsafe_code\|forbid(unsafe` and so missed ADR 0005's "`unsafe`, which the workspace forbids").

## Findings

### 1. `unsafe_code` forbid→deny drops `forbid` on unlisted targets, and the agent-lib confinement has no mechanism (normal)

`021-log-plan.md` D1, Guards table, Doc fixes row 2. `[workspace.lints.rust]` applies to every
target of every member that sets `lints.workspace = true` (all four), not only `lib.rs`/`main.rs`.
The plan re-adds `#![forbid]` at six roots; these 29 targets go from `forbid` to `deny` (an
`#[allow(unsafe_code)]` then compiles): `crates/core/build.rs`, `crates/core/tests/{boundaries,
logging_init,openconnect_output,profile_store}.rs`, `crates/helper/tests/{agent_e2e,hostile,
install_script,lifecycle,logging,manifest,round_trip,subscribe_e2e,tunnel_e2e}.rs`,
`crates/test-support/tests/fake_bin.rs`, `crates/agent/tests/*.rs` (12 files), plus every future
test file. Inside `crates/agent/src` (deny) any module can add `#[allow(unsafe_code)]` and build;
the planned `app.md` text "and nowhere else" is an absolute claim with no guard, and the plan's
Guards table has no row for this lint boundary (`general.md` _Guards_: a lint boundary is a guard;
rule 1 by construction, rule 3 invariant/allow-list/unknown-construct).
Fixed looks like (pick one, state it in D1 and the Guards table):

- **A (preferred, by construction for every other target):** keep workspace `unsafe_code =
"forbid"`; `crates/agent/Cargo.toml` replaces `lints.workspace = true` with its own `[lints.rust]`
  / `[lints.clippy]` copy of the workspace table with `unsafe_code = "deny"` (a comment pointing at
  the workspace table; `app.md` _Workspace_ line gains "except the agent, which copies the table
  with `unsafe_code = deny`, task 021"); `#![forbid(unsafe_code)]` at `crates/agent/src/main.rs`
  and each `crates/agent/tests/*.rs` root (12, listed).
- **B:** the plan's `deny`, plus `#![forbid(unsafe_code)]` at each of the 29 roots above (listed in
  step 1) and a Known limit "a new test or build target gets `deny`, not `forbid`, unless it adds
  the attribute".
  Either way, in the agent library: `#[forbid(unsafe_code)]` on every module declaration in
  `crates/agent/src/lib.rs` except `platform`, and on every module in `platform/mod.rs` except
  `login_item` (rustc E0453 refuses a nested `allow` — by construction); Known limit for items
  written directly in `lib.rs` / `platform/mod.rs`. Guards row G6: invariant "`unsafe` compiles only
  inside `crates/agent/src/platform/login_item.rs`"; threat line (stray `unsafe` elsewhere; not a
  bug inside the five blocks); allow-list = that one file's five fns; default = forbid; evidence =
  a temporary `#[allow(unsafe_code)] unsafe {}` in one forbidden agent module and one test target
  fails `cargo clippy`, recorded in the impl log (then removed). T31 extended to every root listed.
  Class: lint boundary widened at the workspace level. Sibling table:

| shape                                                                      | covered by plan?      |
| -------------------------------------------------------------------------- | --------------------- |
| crate roots lib.rs / main.rs / src/bin                                     | yes (six listed)      |
| integration test crates `crates/*/tests/*.rs` (28)                         | no                    |
| build script `crates/core/build.rs`                                        | no                    |
| agent lib module other than `platform/login_item` (e.g. `ui/`, `runtime/`) | no — deny, allow-able |
| `platform/` sibling modules (`egui_window`, keychain)                      | no — deny, allow-able |
| future new test file / example / bench                                     | no — deny by default  |

### 2. [wording] ADR missing for relaxing the workspace `unsafe` ban; ADR 0005 contradicted

Add to _Doc fixes_ (and set task doc `adr_refs: [0005, 0006]` — orchestrator edit):

- New file `docs/01-technical-specs/01-architecture/decisions/0006-unsafe-for-smappservice.md`:
  ```
  # 6. `unsafe` only for the SMAppService calls

  - Status: accepted
  - Date: 2026-11-26

  ## Context

  Open at login (task 021, FR-AUTO-001) needs `SMAppService.mainApp`; `objc2-service-management`
  0.3.2 exposes it only as `unsafe fn`, and the workspace forbade `unsafe` (ADR 0005 relied on that).

  ## Decision

  `unsafe` is allowed in `crates/agent/src/platform/login_item.rs` only: five one-call blocks, each
  with a `// SAFETY:` comment; every other module and target keeps `forbid(unsafe_code)`.
  Third-party wrapper crates, `msg_send!` and AppleScript login items were rejected.

  ## Consequences

  - ADR 0005's "no `unsafe` in the workspace" now reads "no `unsafe` outside
    `platform/login_item.rs`"; its decision (egui on the Agent's winit loop) is unchanged.
  - **Revisit trigger:** `objc2-service-management` ships safe bindings for these methods → drop
    the `unsafe` and restore the workspace `forbid`.
  ```
- `decisions/0005-egui-on-the-agents-winit-loop.md` stays unchanged (README: never rewritten); the
  new ADR records the amendment.
- `app.md:175` new text (replaces the plan's row): `crates without FFI set #![forbid(unsafe_code)];
the Agent library allows it only in platform/login_item.rs for the SMAppService calls (ADR 0006),
every other Agent module forbids it.`
  Sibling table (sites that state the workspace has no `unsafe`):

| site                                                  | in plan's Doc fixes?                            |
| ----------------------------------------------------- | ----------------------------------------------- |
| `Cargo.toml` `[workspace.lints.rust]`                 | yes                                             |
| `app.md:175`                                          | yes ("nowhere else" unguarded — reworded above) |
| `decisions/0005…md:17` "which the workspace forbids"  | no                                              |
| `decisions/0005…md:21` "no `unsafe` in the workspace" | no                                              |
| `architecture.md:17` core forbid                      | holds, no change                                |
| task doc `adr_refs: []`                               | no                                              |

### 3. [wording] Doc fixes rows without exact new text

Replace the `new` column of these rows in `021-log-plan.md` _Doc fixes_ with:

- `crates/core/src/settings_model/mod.rs:1–26` → add rows `SetOpenAtLogin(_), OpenLoginItems:
busy pass, read-only pass, prompt open ignored` and `LoginItemDone(_): pass in all three`, and the
  paragraph: `The General section (Open at login) is a LoginItemModel: it sends a login-item call
only for a known, toggleable status with nothing in flight, keeps at most one queued intent, and
applies only results that carry its own WindowEpoch and in-flight job.`
- `crates/agent/src/ui/controller.rs:8–11` → `Login-item calls (status, register, unregister,
Open Login Items) run on their own login-item-worker thread, separate from the Settings worker;
results come back as UiMsg::LoginItemDone and are dropped when no Settings window is open.`
- `crates/agent/src/ui/settings_view.rs:1–9` → `The General section is drawn first, above the
banner and the Profile list: the Open at login checkbox, its status note, the Open Login Items…
button (approval pending only) and the inline error.`
- `crates/agent/src/lib.rs:1–4` → `…, and its login-item adapter ([MacLoginItem], the only
module that allows unsafe — ADR 0006).`
  Sibling table: rows checked for exact text — core `lib.rs` (ok), settings_model/mod.rs (no),
  agent lib.rs (partial), platform/mod.rs (ok), controller.rs (no), settings_view.rs (no),
  off_main_thread.rs (ok).

## Non-blocking notes

- accept: `#[allow(unsafe_code, reason)]` on an `unsafe {}` block in tail-expression position needs
  unstable `stmt_expr_attributes`; put it on the method (smallest item) as the plan's "items" says.
- accept: Known limit 4 (NSError code mapped without domain) — read-back decides the checkbox.
- accept: T29 reads the real `status` from an unbundled test binary; read-only, no registration.

## Commands run

| command                                                                           | exit |
| --------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                | 0    |
| `git rev-parse HEAD` / `git log -1 -- 021-log-plan.md`                            | 0    |
| `git ls-files 'crates/*'` (target list)                                           | 0    |
| `git status --short`                                                              | 0    |
| `grep` over app.md, general.md, ADRs, Cargo.toml, requirements.md, interface spec | 0    |
| `grep` over `objc2-service-management-0.3.2` registry source (D1 premise)         | 0    |
