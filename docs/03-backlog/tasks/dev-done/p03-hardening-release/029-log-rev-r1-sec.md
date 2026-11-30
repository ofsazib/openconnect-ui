verdict: FAIL
mode: security
pass_sha: c7d3e52cbae2c78f44d6838b076b24c8a3b3b983

# 029 — review round 1, security pass

Scope: the security surface of the diff only (outbound osascript run, the root-run scripts, the
path/uid guard G1, the outcome mapping G5, the pin check, logs, the Remove → KillSwitchOff
ordering), checks h, i, k. Checks a–g and 4.1–4.2 are the normal review's. Full gate not run, by
policy; run: quick (no preflight, no test-related).

## 4.0 (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

(Tree not clean at the check: the orchestrator's 029-log-orch.md / 029-log-usage.md edits and the
parallel reviewer's 029-log-rev-r1.md.) Security mode skips 4.1–4.2.

## Findings

### F1 — Remove turns the kill switch off before the prompt is answered; a cancelled, refused or failed Remove leaves it off (AC 6, FR-NET-003)

- `crates/agent/src/runtime/helper_check.rs:58-60` (`install_task`): for `HelperOp::Remove`,
  `kill_switch_off_task(helper).await` runs unconditionally before `run_op` — before the user has
  approved the administrator prompt and before `locate` has even checked the bundle. The real
  Helper's `KillSwitchOff` flushes the pf anchor and releases the token (032 §2). If the prompt is
  then cancelled (or the op is refused/fails), the Helper stays installed but the kill switch is
  gone: an engaged switch ("internet blocked" after a drop) is lifted, and an armed switch on a
  connected Tunnel is removed while that Tunnel keeps running unprotected (032 Known limit 24).
  This breaks AC 6 / §4c "the user cancels the prompt → nothing changes" and silently weakens a
  security control (traffic outside the Tunnel). The uninstall script already releases the switch
  itself after bootout (`helper-install.sh` `release_kill_switch`, line 539), as 032's hand-off
  (032 §2 line 47: "unregister first, then … flush the anchor") specifies, so the pre-send is not
  needed for a completed Remove.
- Conflict in the task doc: §9b says "Remove Helper… first sends KillSwitchOff"; AC 6 says
  cancelling changes nothing. Needs the orchestrator / domain to settle; the security reading is
  that the kill switch must not change unless the removal actually runs.
- Fixed looks like: no `KillSwitchOff` on any Remove that ends `Cancelled`, `Refused(_)` or a
  `Failed` before the script changed anything (simplest: drop the pre-send and rely on the
  script's `release_kill_switch`; or send it only from inside the root-run path), with a test per
  outcome; §9b and the `install_task` / controller module docs updated.
- Class: a side effect committed before the authorization it depends on (the administrator
  prompt) is granted.
- Reproduced: out-of-tree probe crate reusing `crates/agent/tests/helper_setup_flow.rs`'s harness
  verbatim (support modules by absolute `#[path]`), test below; it fails on the first shape.

| shape (Remove outcome)                            | KillSwitchOff sent                     |
| ------------------------------------------------- | -------------------------------------- |
| Cancelled                                         | 1 (FAIL)                               |
| Refused(NotBundled)                               | 1 (FAIL)                               |
| Refused(OutsideBundle)                            | 1 (FAIL)                               |
| Refused(OsascriptUnpinned)                        | 1 (FAIL)                               |
| Failed(2) (script refused input, nothing changed) | 1 (FAIL)                               |
| Done                                              | 1 (expected; the script also releases) |

needs permanent test (append to `crates/agent/tests/helper_setup_flow.rs`):

```rust
#[test]
fn rev_remove_not_done_keeps_kill_switch() {
    use ocui_core::helper_setup::Refusal;
    for outcome in [
        InstallOutcome::Cancelled,
        InstallOutcome::Refused(Refusal::NotBundled),
        InstallOutcome::Refused(Refusal::OutsideBundle),
        InstallOutcome::Refused(Refusal::OsascriptUnpinned),
        InstallOutcome::Failed(FailCode(2)),
    ] {
        let fake = Arc::new(FakeHelper::start(Some(TunnelState::Idle {})));
        let installer = RecordingInstaller::new(BUNDLE, outcome);
        let mut h = harness(fake.path(), installer, Duration::from_millis(1));
        h.pump_checked();
        h.handle(UiMsg::HelperRequest(HelperOp::Remove));
        h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
        assert_eq!(fake.of_kind("KillSwitchOff").len(), 0, "{outcome:?}");
        h.shutdown();
    }
}
```

## Probes (new; all pass unless marked)

| probe                                                                                                                                                                                                                                                                                                                  | result                                                     |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| Real `/usr/bin/osascript` round trip (built text minus `with administrator privileges`, script records `$0 $# $1`) for app names `a'; touch …;'.app`, `x" & (do shell script "touch …") & ".app`, `b\".app`, `c$(touch …).app`, ``d`touch …`.app``, `e¬ <nbsp>é\n(literal).app`, `f%s*?[].app`, `g\'\\".app`, `-h.app` | bytes equal, argc 1, uid 501; no marker file created       |
| Same round trip, Unicode siblings the control-char check lets through: U+2028, U+2029, U+0085, U+FEFF, NFD `é`, U+200B, U+201C/D, U+FF07/FF02                                                                                                                                                                          | bytes equal for all (no normalisation, no line split)      |
| `CheckedScript::new` shapes: bundle `/`, empty, relative, trailing `/`, `//`, `/./`, `/../`; script of the other kind, outside, case-changed name                                                                                                                                                                      | all `OutsideBundle`                                        |
| `CheckedScript::new`: LF, CR, TAB, DEL → `ControlChar`; 0xFF → `NotUtf8`; > 900 bytes → `TooLong`                                                                                                                                                                                                                      | as documented                                              |
| Bundled `install.sh` with hostile `CFBundleIdentifier` (`com.x.y; touch …`, `…/../../etc`, upper case, leading `-`, a dict)                                                                                                                                                                                            | each refused `invalid --bundle-id`, exit 2, nothing run    |
| Bundled `install.sh <uid>` with `501; touch …`, `--prefix`, `0`, `4294967295`, `0501`, empty, `501 502`, `+501`, ` 501`                                                                                                                                                                                                | each refused `invalid --allowed-uid`                       |
| `install.sh 501 --prefix` (2 args); `uninstall.sh x`                                                                                                                                                                                                                                                                   | usage refusal, exit 2                                      |
| `helper-install.sh --allowed-uid <other uid>` as a user (dry run); `--allowed-uid` with uninstall; repeated                                                                                                                                                                                                            | refused each                                               |
| `--openconnect-dir` `/tmp/a/../x`, embedded LF, relative, trailing `/`, `//x`                                                                                                                                                                                                                                          | refused each                                               |
| Existing `remove_sends_kill_switch_off_first`, `tray_and_settings_at_once_run_once`                                                                                                                                                                                                                                    | pass (single run under concurrent tray + Settings)         |
| Log lines added (`helper_check`, `helper_op`, `helper_op_started`)                                                                                                                                                                                                                                                     | kinds, op names and integer codes only; no path, no stderr |
| Remove outcome ≠ Done → kill switch untouched                                                                                                                                                                                                                                                                          | FAIL (F1)                                                  |

## Notes (non-blocking)

- `make security` exits 2 on this branch: `cargo audit` / `cargo deny` deny yanked `sha2 0.11.2`
  (Cargo.lock and crates/it/Cargo.lock). Both lock files are identical to `origin/dev`
  (862d17c), so this is pre-existing on dev, not from this diff (the impl log's run at 6c426d7 was
  green; the yank is newer). gitleaks, osv-scanner and semgrep: no issues. Proposed: defer to a
  dev-side chore task (`cargo update -p sha2`).
- README "remove the Helper by hand" omits the kill switch's pf anchor and state file (and the
  log/socket dirs); a hand removal with the switch engaged leaves the internet blocked (fail
  closed, not a leak). Proposed: accept, or add `sudo pfctl -a com.apple/250.<id> -F rules` and the
  state-file `rm` in the same doc fix.
- Known limits 1, 4 and 11 (user-writable bundle approved as root) are the accepted trust
  boundary; nothing in the probes went beyond them.

## Commands run

| command                                                                                                 | exit                         |
| ------------------------------------------------------------------------------------------------------- | ---------------------------- |
| `git fetch origin`                                                                                      | 0                            |
| `git diff origin/dev...HEAD` (stat, files)                                                              | 0                            |
| out-of-tree probe `/tmp/rev029probe` (`cargo run`, quoting round trip ×2, `CheckedScript` shapes)       | 0                            |
| bundled wrapper / `helper-install.sh` shell probes in `/tmp/rev029c`                                    | refusals as tabled           |
| `make security`                                                                                         | 2 (pre-existing yanked sha2) |
| `make x CMD="cargo nextest run -p agent --test helper_setup_flow -E '…'"`                               | 0                            |
| out-of-tree probe `/tmp/rev029probe2` (`cargo test --test probe rev_remove_not_done_keeps_kill_switch`) | 101 (F1)                     |
| `node scripts/test-evidence.mjs check --app app --task-doc …`                                           | 0 (reuse: no)                |
