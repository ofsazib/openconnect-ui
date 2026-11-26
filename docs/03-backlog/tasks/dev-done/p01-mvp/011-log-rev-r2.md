verdict: FAIL
mode: normal
pass_sha: 092c27e

# 011 — code review round 2

run: quick. Full gate not run, by policy; scoped to the diff. No preflight, baseline or
test-related (run level quick). Reviewed HEAD 092c27e (code fac6f1f), working tree as left (only
the orchestrator's `011-log-usage.md` dirty).

## 4.0 reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

Reason: quick run, no evidence report. 4.1 run (r2's new tests + lint/types); 4.2 not run (quick).

## 4.1 new tests

`cargo fmt --check`, `clippy --workspace --all-targets --all-features -D warnings`: pass.
T58 `edit_access_follows_state`, T11b `replacing_the_form_while_dirty_prompts`, T11c
`duplicate_while_dirty_prompt_answers`, T39 `has_password_default_table` (core, 4/4);
T32b `stale_password_retry_spares_a_live_account`, T32c `retry_kinds_live_table`, T49b
`set_value_follows_state` (agent, 3/3): pass. `make security`: exit 0.

## Round 1 findings re-checked

| finding                                                               | status | evidence                                                                                                                                                                                                                                                                                                                  |
| --------------------------------------------------------------------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 (normal + security F1) stale password retry deletes a live account | fixed  | r1 repro (both logs' probe bodies, `Move{None}` and `Move{Some}` back) → alice kept (Q2); `written` scoped to `(id, u)` only (Q4: another Profile's `(q, alice)` write and `(p, carol)` keep `Password(p, alice)`, which is then deleted)                                                                                 |
| F2 G4 bypass via AccessKit `SetValue`                                 | fixed  | Q5: 4 states × {Name, Server, Password} × {SetValue, ReplaceSelectedText, AX Focus + type, click + type, Focus + paste}: no change in read-only, prompt, and password under Remember off; positive controls (editable) change; Q6: SetValue on the Remember-off password then Remember on + Save → buffer empty, no `Set` |
| F3 Duplicate drops unsaved edits                                      | fixed  | T11b/T11c (read assertions: Discard → revert + job; Save → Save then Duplicate; refused → edit kept; cap → nothing); `select` keeps the Save's Keychain banner                                                                                                                                                            |
| sec note `has_password` default body                                  | fixed  | trait method required; workspace builds with every impl stating it                                                                                                                                                                                                                                                        |

## Findings (most severe first)

### F1 — Delete with a directory-fsync failure removes the Profile but leaves its password and Session cookie in the Keychain, with no retry and no UI path left to remove them

- `crates/agent/src/runtime/settings_worker.rs` `Job::Delete` (`match repo.delete(id)` → `Err(e) => Outcome::DeleteRefused(e)`), with 001's `ProfileStore::commit` (`crates/core/src/profile/store.rs:295-298`): on `SaveFail::AfterRename` the new list (without the Profile) is committed in memory and on disk, and `Err(Io)` is returned (001 test `dir_sync_failure_keeps_new_list`).
- What's wrong: the worker treats every delete `Err` as "nothing changed": no `delete_all_for_profile`, no `StaleItem::AllOf`. The Profile is gone from the list and the file, so neither Delete nor Forget can reach its items again; the password stays in the Keychain for good. The window shows `Not changed: …` while the row disappears. AC5 ("on confirm the Profile, its password and its cookie are removed") and architecture _Data_ ("Keychain items removed by … Profile deletion") fail on this path. Known limit 6 covers only Save (where the next Save repeats the Keychain steps); Known limit 4 assumes the Profile still exists.
- Reproduced (probe Q1, `WorkerCore` + `Recording` + real `TempRepo` wrapped so `delete` behaves like 001's `AfterRename`): outcome `DeleteRefused(Io(Other))`, Profile not listed, `stale == []`; a later Save and Forget of another Profile make no call for it; `get(p, alice)` still `Ok`.
- Fixed looks like: on a delete `Err`, if `id` is no longer in `repo.list()`, run the Keychain step as on `Ok` (`delete_all_for_profile(id)`, `AllOf(id)` on failure) and report it as deleted (or a banner that says the Profile was deleted); plus a permanent worker test (below). A Known limit instead is not enough: the secret has no removal path left in the app.
- Class: a store write that commits but reports an error, followed by Keychain steps skipped for good.
- needs permanent test

| shape                                                | result                                                                                        |
| ---------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| Delete, `AfterRename` (dir fsync fails after rename) | **password + cookie orphaned, no retry (FAIL, Q1)**                                           |
| Delete, `BeforeRename` / `ReadOnly` refusal          | Profile kept, items kept: correct (T29-style refusal; Delete/Forget still possible)           |
| Save, `AfterRename`                                  | Known limit 6: next Save repeats the Keychain steps (form still dirty, baseline username old) |
| Duplicate, `AfterRename`                             | copy listed, no credential involved; only the `Not changed` banner is wrong (note)            |
| Delete `Ok`, `delete_all` fails                      | `AllOf(id)` retried later (T32c)                                                              |
| Forget                                               | no store write; failure → banner, user can retry                                              |

```rust
// crates/agent/tests/settings_worker.rs — a repo that commits the delete and then reports Io (001 AfterRename)
struct AfterRename(TempRepo);
impl ProfileRepo for AfterRename { /* delegate all; */
    fn delete(&mut self, id: ProfileId) -> Result<(), StoreError> {
        self.0.delete(id)?; Err(StoreError::Io(std::io::ErrorKind::Other)) } }
#[test]
fn delete_committed_with_io_error_still_removes_keychain_items() {
    let mut inner = TempRepo::new();
    let p = inner.seed("Work", "alice");
    let mut repo = AfterRename(inner);
    let creds = Recording::new();
    creds.inner.set(p, &u("alice"), &pw("secret-1")).unwrap();
    let r = WorkerCore::new().run(Job::Delete(p), &mut repo, creds.as_ref());
    assert!(!r.list.iter().any(|x| x.id() == p));
    assert!(stored(&creds, p, "alice").is_none(), "{:?}", r.outcome); // fails today
}
```

## Ruling on the proposed Known limit 15

Accept, with a corrected parenthetical. Probe Q3 shows the same outcome for shapes the proposed
text leaves out: `DropOld` with Remember on and no password typed (`keychain_plan`
`(None, NotStored)` row), and `Move{None}` where nothing is under the other username. In both, the
item is kept and the window shows `Stored`. When the retry heals inside the back-Save, the orphan
is deleted (`NotStored`), so the limit only holds while the delete keeps failing. Exact text for
the task doc §8, after Known limit 14:

`  15. An old username's password whose delete failed and that becomes the saved username again through a Save that stores no password under it (Remember off, no password typed, or a failed set) is kept: the retry drops the entry because the account is live, and the window shows it as stored (Forget password removes it).`

## Probes (new in round 2)

| #   | probe                                                                                                     | result                                                                     |
| --- | --------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| Q1  | Delete with 001 `AfterRename` shape                                                                       | **orphaned items, F1**                                                     |
| Q2  | r1 F1 repro, `Move{None}` and `Move{Some}` back, then Save other + rename self                            | alice kept (fixed)                                                         |
| Q3  | back to the stale username with no write: DropOld failing / DropOld healed / Move{None} nothing under bob | kept + `Stored` / deleted + `NotStored` / kept + `Stored` (Known limit 15) |
| Q4  | `written` scope: another Profile writes the same username; same Profile writes a third username           | entry kept in both; later deleted; other Profile's item intact             |
| Q5  | 60-cell AccessKit/keyboard matrix (above)                                                                 | no edit where disabled; controls edit                                      |
| Q6  | AX SetValue on Remember-off password, then Remember on + Save                                             | buffer empty, no `Set`                                                     |

## Notes (non-blocking)

- accept: `is_live` for `Password` keeps an orphan in the Known limit 15 shapes; `written` alone covers every worker write. `is_live` also covers future writers outside the worker (012's connect prompt). Guard-related, flagged.
- note: `DuplicateRefused` with `AfterRename` shows `Not changed: …` while the copy appears in the list. Fix it together with F1's banner if cheap, or defer to a follow-up UX task.

## Commands run

| command                                                                                                                                                                                                                                                 | exit               |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------ |
| `git fetch origin`                                                                                                                                                                                                                                      | 0                  |
| `git diff origin/dev...HEAD --stat`; `git diff 4efb47d fac6f1f`                                                                                                                                                                                         | 0                  |
| `node scripts/test-evidence.mjs check --app app --task-doc …011-settings-window….md`                                                                                                                                                                    | 1 (reuse: no)      |
| `make x CMD="cargo nextest run -p agent --test zz_rev011_r2_probe --no-capture"` (Q1–Q4, temp file)                                                                                                                                                     | 100 (Q1 fails: F1) |
| `make x CMD="cargo nextest run -p agent --test zz_rev011_r2_ax --no-capture"` (Q5–Q6, temp file)                                                                                                                                                        | 0                  |
| `make x CMD="cargo fmt --all --check && cargo clippy … -D warnings && cargo nextest run -p ocui-core -E '…T58,T11b,T11c,T39' && cargo nextest run -p agent -E '…T32b,T32c,T49b'"` (first try failed fmt on my temp probes; rerun after moving them out) | 0                  |
| `make security`                                                                                                                                                                                                                                         | 0                  |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                                          | 0                  |

## Addendum: blocking rule from round 2 (reviewer-rare.md → Round 2 and later)

verdict: PASS
mode: normal
pass_sha: 092c27e

The coordinator asked which item on the closed list makes F1 above blocking. None of them does:

| list item                                                                                                 | applies to F1?                                                                                                                                                                           |
| --------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| an earlier blocking finding not fixed, or a sibling of its class                                          | no: r1 F1's class is a deferred delete keyed by a reusable account; F1 here is a Keychain step skipped after a store write that commits but returns an error. r1 F2 and F3 are unrelated |
| a defect in lines changed since r1's reviewed HEAD (`git diff bd4b6c2 HEAD`), or one those changes caused | no: r2 changed only `self.retry(repo, creds)` in `Job::Delete`; the `Err(e) => DeleteRefused(e)` arm is round 1 code, and the r2 change doesn't cause or worsen the problem              |
| a broken non-negotiable invariant                                                                         | no: the password and cookie stay in the macOS Keychain only (no leak to argv, env, file or log); it is an orphaned item, not a broken storage rule                                       |
| a check h issue on a `security_sensitive` task                                                            | no: no exposure and no guard bypass (G3 is about not deleting another Profile's items, and it holds); it is a cleanup gap on a rare I/O failure                                          |
| a failing test or gate step                                                                               | no: only my temporary probe Q1 failed; every suite test and gate step I ran passed                                                                                                       |

Re-labelled: F1 becomes a non-blocking note.

- defer (round 1 missed it; the defect is in round 1 code): when Delete hits 001's `AfterRename` (directory fsync fails after the rename), the Profile is removed but its password and Session cookie stay orphaned in the Keychain with no retry, and the banner says `Not changed`. Proposed follow-up task: on a delete `Err`, if the id is no longer listed, run `delete_all_for_profile` (with `AllOf` on failure) and correct the banner; add the permanent worker test from F1 above. The same task should fix the `Duplicate` + `AfterRename` banner note. Credential-related, flagged.

Round 1 findings are all fixed. Fix-round check b holds: every row of the round 1 `needs permanent test` and sibling tables has a permanent test, and I ran them (T32b, T32c, T49b, T58, T11b, T11c, T39). The Known limit 15 ruling and its exact text above stand. Final verdict: PASS.
