verdict: FAIL
mode: normal
pass_sha: a33475962b7dca9c23ba2b30573413672d93a493

# 010 review, round 3 (normal)

I did not run the full gate, by policy. The review is scoped to the diff via the new and changed tests. This is `run: quick`, so 4.2 `test-related` was skipped by the spawn rule. Round 2 rules apply (changed lines: 87f6503 fix, 3da2a6f Profiles sync, 8e23b60 merge resolution).

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## 4.1 New and changed tests (run on the branch's working tree)

| run | result |
| --- | --- |
| `cargo fmt --all --check` | 0 |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | 0 |
| agent + core `test(marker) \| binary(reconnect_flow) \| binary(settings_flow) \| binary(menu_flow) \| test(reconnect::) \| test(marker_file)` | 69 passed (T31, T37, T38, T38b, T35 `fifo`, T20m included) |
| `make security` | all scanners passed |
| `node scripts/claims-scan.mjs` | 122 lines, all under `docs/03-backlog/` |

Plan check (Fix Round 3):
- r2 F1 is fixed safe by construction, as planned. There is one `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY` open, then `fstat` and the capped read on that handle. `sync_dir` uses `O_DIRECTORY | O_NONBLOCK`. The T37/T38/T38b assertions match the plan rows. r2 F1's sibling table maps to T37 (7 shapes) and T38 (both races), and both ran green.
- The architecture move is acceptable. Core keeps the codec and still takes no OS crate (`#![forbid(unsafe_code)]`). The flag opens are in `platform/files.rs` (macOS-gated, `nix` is a workspace dependency). `runtime/marker_file.rs` uses `std::fs` like the existing `agent/src/profiles.rs` and core's Profile store do. The module doc claims (ELOOP, no FIFO block, nothing swapped in is read, the 7-row table) were each checked by a probe below.
- The merge with 011 is fine. The resolution in controller.rs, lib.rs, runtime/mod.rs and core lib.rs is additive. 011's arms (`OpenSettings`, the `Exit` discard of Settings state) are unchanged, and the driver is still spawned and fed. `settings_flow` passes with the new deps.

## Findings

### F1 (medium, blocking: 3da2a6f, interaction with merged work §9b; AC6 / §1 Objective) Deleting the reconnecting Profile in Settings leaves the policy retrying a Profile that no longer exists. The menu then has no `Cancel reconnect` item, and the run ends with a misleading "reconnect failed" give-up

- Where: `crates/agent/src/runtime/reconnect.rs`, the `DriverMsg::Profiles(list)` arm (`deps.profiles.clone_from(list); continue;`). It replaces the list but never checks the policy's own Profile. Each later `Attempt` then hits the `None => drop(result)` branch, which gives `Failed(TaskEnded)`, a counted failure.
- Reproduced with a temporary probe (a copy of the `reconnect_flow` harness, now deleted). `connected_then_drop`, then `h.handle(settings_done(vec![]))`, then advance through each delay:
  - The status reads `Reconnecting to unknown Profile (attempt 1..8) in N s…` for about 3 minutes (2+4+8+16+32+60+60+60 s).
  - It ends with `Error: reconnect failed — gave up after 8 attempts`. 0 Connect frames are sent.
  - The menu items are Status, `No Profiles — open Settings…`, Settings, View logs, Quit. There is no `Cancel reconnect` row, because the Profile row is gone. The only way to stop it is Quit.
- Why it's wrong: §1 says the policy stops "when retrying can't help", and a deleted Profile can't be retried. AC6's user stop (`Cancel reconnect`) is unreachable in this state. T20m asserts 0 Connect frames for the deleted case but doesn't assert the policy state or the menu.
- Fixed looks like: when the new list no longer holds the Profile the policy is `Waiting`/`Attempting` for, the driver ends the policy without writing a marker. That means `Idle` (the view clears, the status falls back to the link state) and a `CancelAttempt` for a running attempt. This could be a `Cancel`-like input that doesn't write a marker, or a dedicated `ProfileGone`, logged with the kind only. Extend T20m: after the delete, the view is `None`/Idle, the status is not `Reconnecting…`, and advancing the clock by 10 minutes sends 0 frames and shows no give-up text. Add a core table row if a new input is added.
- Class: driver state copied from another component and changed at run time (the 011 Settings store). The rule is that a Profile change reaching the driver must re-check every piece of driver state keyed by a Profile id.

| shape | result |
| --- | --- |
| delete the Profile while `Waiting` | retries 8 times as "unknown Profile", then "reconnect failed" → FAIL |
| delete the Profile while `Attempting` (attempt 1 sent) | status `Reconnecting to unknown Profile (attempt 1)…`, no Cancel row → FAIL |
| rename the Profile while `Waiting` | status `Reconnecting to Home (attempt 1) in 2 s…` (pass) |
| edit the server while `Waiting` | the next Connect carries the edited Profile (T20m, pass) |
| delete another Profile while `Waiting` | the policy is unaffected (by construction: the list is replaced and the policy is keyed by its own id; pass) |
| delete the Profile after `GaveUp` | shows the give-up error only, no retry (pass) |

Probe (`needs permanent test`; it goes in `crates/agent/tests/reconnect_flow.rs` with its harness):

```rust
#[test]
fn deleted_profile_ends_the_policy() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    h.handle(settings_done(Vec::new()));
    h.drain_quiet();
    assert!(!h.status().starts_with("Reconnecting"), "{}", h.status()); // fails today
    for d in [2u64, 4, 8, 16, 32, 60, 60, 60] { h.clock.advance(Duration::from_secs(d)); h.drain_quiet(); }
    assert!(!h.status().contains("gave up"), "{}", h.status());         // fails today
    assert_eq!(fake.of_kind("Connect").len(), 0);
    h.shutdown();
}
```

## Probes (new or differing from the impl log)

| probe | result |
| --- | --- |
| hardlink at the path to an outside regular file (same uid) | read (`Ok(Some(at = 9))`): a regular file, nothing followed; note N2 |
| symlink at the path to `/dev/zero`, `/dev/tty`, `/dev/stdin` | `NotRegularFile` in about 4 µs (pass) |
| sparse 1 TiB regular file | `TooLarge` from `fstat`, no read (pass) |
| 1024-byte marker / 1025-byte marker | `Ok(Some)` / `TooLarge` (pass) |
| marker directory itself a symlink to a directory | followed for save and load, as the module docs state (pass) |
| save with a directory at the marker path | `Err(Io(IsADirectory))` (pass; Known limit 11) |
| delete or rename the reconnecting Profile through Settings (`UiMsg::SettingsDone`) | F1 |

State matrix: not applicable (not `security_sensitive`).

## Notes (non-blocking)

- N1 accept: `runtime/marker_file.rs` does file I/O outside `platform/`. This matches the project's existing practice (`agent/src/profiles.rs`, core's Profile store) and keeps the code that needs OS flags in `platform/files.rs`. architecture.md line 37 ("Only `platform/` modules touch the OS") is read as the OS services listed on line 5, not `std::fs`.
- N2 accept: a hardlink at the marker path to another file the same uid owns is read. It is a regular file and no link is followed. The impact is at most Known limit 11 (no secret in the file).
- N3 accept: the imp log reports that an attempt already running when Settings edits its Profile keeps the Profile it started with. That is consistent with Known limit 5 for in-flight attempts.
- N4 defer (already deferred by the orchestrator): the same class in task 004's Profile store reader and in task 009's `ensure_private_dir`.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git diff --stat origin/dev...HEAD`, `git show 87f6503`, `git show 3da2a6f`, `git diff origin/dev...HEAD -- <merge files>` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc <010 doc>` | 1 (reuse: no) |
| `make x CMD="cargo fmt --all --check"` | 0 |
| `make x CMD="cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"` | 0 |
| `make x CMD="cargo nextest run -p agent -p ocui-core --all-features --locked -E '<filter above>'"` | 0 (69 passed) |
| `make x CMD="cargo nextest run -p agent --test zz_probe_010r3 ..."` (temporary probe, deleted) | 0 (F1 output) |
| `make x CMD="cargo nextest run -p agent --test zz_probe_010r3b --no-capture"` (temporary probe, deleted) | 0 |
| `make security` | 0 |
| `node scripts/claims-scan.mjs` | 0 |
