verdict: FAIL
mode: scoped
pass_sha: 20463e3a7adfc33d2693aacfc1f4d5966258aecf

# 029 — review round 2, scoped (sec F1 + sec note 2)

Scope: round 1 security F1 (Remove sent `KillSwitchOff` before the admin prompt was answered; fix
4ff9f48) and sec note 2 (README manual removal). Diff read: `git diff c7d3e52..20463e3`. Full gate
not run, by policy; run: quick, so no preflight and no test-related (4.2 skipped by the run level).

## 4.0 (app)

Not run this round (tree clean; the scoped new-test run below is the evidence).

## New tests (4.1)

| command                                                                                                               | result                                                                                                   |
| --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `make x CMD="cargo nextest run -p agent --test helper_setup_flow"`                                                    | 8/8 pass, incl. `rev_remove_not_done_keeps_kill_switch`, `remove_runs_uninstall_without_kill_switch_off` |
| `make x CMD="cargo clippy -p agent --all-targets --all-features --locked -- -D warnings"` + `cargo fmt --all --check` | 0 (only the pre-existing clippy.toml `LocalPeerPid` config warning)                                      |

## Sec F1 — fixed

- `install_task` no longer takes the endpoint and sends nothing to the Helper (by construction:
  no `HelperEndpoint` in scope). The only remaining `kill_switch_off_task` caller is the 032
  `Turn Off Kill Switch` effect (`controller.rs:1561`); `effect_of` (core) maps the setup effects
  to `HelperOp` / `CheckHelper` / `NudgeLink` only.
- Permanent test `rev_remove_not_done_keeps_kill_switch` asserts what the round 1 probe asserted,
  with the 5 sibling shapes plus `Done`; Test table rows 116–117 present.

| shape                      | result                                            |
| -------------------------- | ------------------------------------------------- |
| Cancelled                  | 0 KillSwitchOff (pass)                            |
| Refused(NotBundled)        | 0 (pass)                                          |
| Refused(OutsideBundle)     | 0 (pass)                                          |
| Refused(OsascriptUnpinned) | 0 (pass)                                          |
| Failed(2)                  | 0 (pass)                                          |
| Done                       | 0 (pass; the script releases after bootout)       |
| Install / Update ops       | no Helper I/O in `install_task` (by construction) |

Class sweep in 029-log-imp-r2.md: finding → rule → siblings, present.

## Sec note 2 — README manual removal: done

`pfctl -a com.apple/250.<id> -F rules` and `rm …/Application Support/<id>/killswitch.toml` match
`helper-install.sh` `release_kill_switch` / `paths()`, and run after the bootout (so a Helper restart
can't restore the rules).

## Findings

### F1 [wording] "a failed Remove leaves the kill switch as it was" is false for a failure after bootout

- `helper-install.sh` `do_uninstall` (line 538+) runs `unload` → `release_kill_switch` → the file
  removals, then `exit 1` when `LEFT=1` (for example the openconnect copy directory holds an extra
  file, or a path is not a file). Such a Remove ends `Failed(1)` with the kill switch already
  released. The code is right (the Helper is gone by then); only the claim is too broad. The code
  docs in `helper_check.rs` say "before the script ran" and are correct.
- Class: an absolute claim over an open set ("failed"). Shapes: bootout fails → kept (claim true);
  pfctl -F fails → released attempt, exit 1 (claim false); copy dir has extra entries → released,
  exit 1 (false); plist is a directory → released, exit 1 (false); refused input (exit 2, before
  unload) → kept (true).
- Replacements:
  - `README.md:68-69`: old `(a cancelled or failed`␤`Remove leaves the kill switch as it was).` →
    new `(a cancelled Remove, or one that fails`␤`before the job is stopped, leaves the kill switch as it was).`
  - task doc `029-…-admin-prompt.md:167-168`: old `so a cancelled, refused or`␤`failed Remove changes nothing (AC 6).` →
    new `so a cancelled or refused Remove, or one`␤`that fails before the bootout, leaves the kill switch as it was (AC 6).`

## Not reviewed

Everything outside sec F1 and sec note 2 (the normal review's round 2 scope); test-related (run
level quick); `make security` (pre-existing KF-017, yanked sha2, lock files identical to dev).

## Commands run

| command                                                                                                              | exit |
| -------------------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`; `git pull --ff-only`                                                                             | 0    |
| `git diff c7d3e52..HEAD`                                                                                             | 0    |
| `make x CMD="cargo nextest run -p agent --test helper_setup_flow"`                                                   | 0    |
| `make x CMD="cargo clippy -p agent --all-targets --all-features --locked -- -D warnings && cargo fmt --all --check"` | 0    |
