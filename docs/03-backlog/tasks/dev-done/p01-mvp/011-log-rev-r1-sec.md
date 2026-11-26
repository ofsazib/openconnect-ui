verdict: FAIL
mode: security
pass_sha: bd4b6c2cb38dbbd018f1e2f5d209687d8d47e6ce

# 011 — review round 1, security pass

run: quick. Full gate not run, by policy; security pass skips 4.1–4.2 (the normal review runs them); run level quick: no test-related.

## 4.0 (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## Findings

### F1 — A retried stale `delete(id, old username)` removes the live saved password after the user switches back to that username (G2 bypass)

- Where: `crates/agent/src/runtime/settings_worker.rs:212-221` (`WorkerCore::retry`) with `:368-379` (`drop_old` records `StaleItem::Password(id, old)`); nothing drops the entry when a later Save writes that same account.
- What's wrong: G2's invariant (plan, Guards row G2) is "a stored item is deleted without a move only when Remember was turned off from a `Stored` baseline or the baseline is `NotStored`". A `StaleItem::Password(id, alice)` stays queued while the retry keeps failing; when a later Save moves the password back to `alice` (`set(id, alice)` succeeds), the next Save (any field edit, plan `Keep`) retries `delete(id, alice)` and removes the password the user just saved under Remember on. The checkbox then shows off; no banner. Known limit 13 covers only the cookie half (`StaleItem::Cookie`); the plan's _Siblings_ row "Stale retries … ids are never reused" covers id reuse, not username reuse.
- Reproduced (probe below, `Recording` + real `ProfileStore`): Save 1 alice→bob `Move{None}`, `delete` fails `AccessDenied` → stale `alice`; Save 2 bob→alice while `delete` still fails (`set(alice)` ok) → password under alice present; heal; Save 3 rename only (`Keep`) → `get(id, alice)` = NotFound, outcome `Saved{status: NotStored, keychain: Done}`.
- Fixed looks like: a Keychain write of an account clears its stale entry — after a successful `set(id, u)` (plans `Set`, `Move`) remove `StaleItem::Password(id, u)` from `stale`; or `retry` skips (and drops) `Password(id, u)` when `u` is the Profile's current saved username in the repo. Plus a permanent worker test (probe below) and a row in T32's table.
- Class: retry list of deferred deletes acting on an account that has since become live again.
- needs permanent test

| shape                                                                 | result                                   |
| --------------------------------------------------------------------- | ---------------------------------------- |
| Save 2 = `Move{old: bob, None}` back to alice, Save 3 = `Keep`        | **live password deleted**                |
| Save 2 = `Move{old: bob, Some(typed)}` back to alice, Save 3 = `Keep` | **live password deleted**                |
| Save 2 back to alice with retry succeeding (delete healed)            | safe (retry runs before the set)         |
| Save 3 = `Set(new)` for alice                                         | safe (retry deletes, then set re-stores) |
| third job = `Forget(id)`                                              | intended deletion                        |
| `StaleItem::AllOf(id)` after Delete                                   | safe (ids never reused; probe e)         |
| `StaleItem::Cookie(id)`                                               | same class, covered by Known limit 13    |

```rust
// crates/agent/tests/settings_worker.rs (uses recording::{Recording, TempRepo})
#[test]
fn stale_password_retry_spares_a_live_account() {
    let mut repo = TempRepo::new();
    let creds = Recording::new();
    let mut core = WorkerCore::new();
    let id = repo.seed("Work", "alice");
    creds.inner.set(id, &u("alice"), &pw("pw-alice")).unwrap();
    creds.fail("delete", CredentialError::AccessDenied);
    let _ = core.run(save(Some(id), "Work", "bob", KeychainPlan::Move { old: u("alice"), password: None }), &mut repo, creds.as_ref());
    let _ = core.run(save(Some(id), "Work", "alice", KeychainPlan::Move { old: u("bob"), password: None }), &mut repo, creds.as_ref());
    creds.heal();
    assert!(creds.inner.get(id, &u("alice")).is_ok());
    let _ = core.run(save(Some(id), "Work Renamed", "alice", KeychainPlan::Keep), &mut repo, creds.as_ref());
    assert!(creds.inner.get(id, &u("alice")).is_ok(), "retry deleted the live password");
}
```

## Probes (security pass; all differ from or add to the impl log)

| #   | probe                                                                                                                                                                         | result                                                                                                                                                                            |
| --- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| a   | planted password typed, Remember on, username changed, Save: `Debug`/`{:#?}` of `SettingsState`, `SettingsView`, `FormBuffers`, effects, `Job`, `PlanKind`                    | no password; no name/username/server either (0 hits)                                                                                                                              |
| b   | `keychain_plan` with Remember off × status {Stored, NotStored, Unknown} × baseline {on, off} × {new, same user, changed user}, typed password given                           | no `Set`/`Move{typed}` in 18 cells; reducer: SetRemember(false) clears the buffer, Save → `Keep`                                                                                  |
| c   | password shapes CR, LF, CRLF, NUL, `\n` alone, 1025 B, 1026 B (multibyte), 1024 B, with space                                                                                 | refused with fixed field text / accepted (1024 B, space); reducer refused → no job                                                                                                |
| d   | worker logs (`capture_logs`) over save ok, set Locked, move with delete AccessDenied, NotUnique refusal, invalid username, forget fail, delete fail                           | ids, op and error kinds only; no password, name, username, server, refused value; positive controls present                                                                       |
| e   | real throwaway Keychain: A and B share username `shared`, C's username `<A id>:shared`; Forget B, then Delete A                                                               | B's password+cookie gone, A intact after Forget; after Delete A only C's item remains                                                                                             |
| f   | read-only (Unavailable) with buffers edited through `form_mut` and a typed password: Save, DeleteClicked, ForgetClicked, Duplicate, Add, Answer(Save/Confirm), CloseRequested | no write job; busy: Save, Save, CloseRequested, Answer(Save) → 1 job                                                                                                              |
| g   | Delete on the active Profile; Profile becomes active between click and confirm                                                                                                | no prompt / Confirm → no job                                                                                                                                                      |
| h   | `PasswordBuffer`, `FormBuffers`, `Job`, `SettingsState`: Clone? `PasswordBuffer`: Display? (autoref trait probe)                                                              | none implemented                                                                                                                                                                  |
| i   | stale `delete(old)` retried after switching back to that username                                                                                                             | **FAIL — F1**                                                                                                                                                                     |
| j   | egui 0.37 password `TextEdit` source: copy/cut, AccessKit value, IME purpose                                                                                                  | copy/cut skip the clipboard (`copy_if_not_password`); AccessKit value masked; per-frame plaintext copies (`prev_text`, undoer) = Known limit 3                                    |
| k   | production `CredentialStore` chain for `has_password`                                                                                                                         | `LazyStore` forwards to `KeychainStore::has_password` (attribute search, `load_data` default false in security-framework 3.7.0); no production store uses the `get`-based default |
| l   | Linux-only advisory crates (`zbus`, `zvariant`) on the aarch64-apple-darwin graph                                                                                             | absent (`cargo tree -i` prints nothing); `app-security.test.mjs` 30/30                                                                                                            |
| m   | `epaint_default_fonts` licence exception                                                                                                                                      | keyed to that crate only; `cargo deny` licences ok                                                                                                                                |
| n   | `unsafe` added by the diff                                                                                                                                                    | none                                                                                                                                                                              |

## Checks h, i, k

- h: `make security` exit 0 on this tree (gitleaks clean, audit/deny/osv/semgrep pass; the three new ignores are the zbus/zvariant Linux-only advisories, double-guarded by `[bans]`). Secrets: the typed password lives in `PasswordBuffer` (SecretString, redacted Debug, no Clone/Display), reaches the worker only inside `KeychainPlan::Set/Move` as 004's `Password`; never in argv/env/files/logs (probes a, d). G3 holds on a real Keychain (probe e). The G2 retry bypass is F1.
- i: claims re-checked for the security surface (`keychain.rs` "no item data is loaded", worker module "Log lines carry Profile ids and error kinds", ADR 0004 / deny.toml exception scope): hold (probes d, k, m). The worker module doc's stale-retry description and the plan _Siblings_ row "Stale retries … yes" are contradicted by F1 (fixed with F1's code).
- k: F1 is a security-guard bypass (G2 protects stored credentials) → blocking.

## Notes (non-blocking)

- accept: `Remember off` + `Unknown` status + username change → `Move{None}` re-stores an existing item under the new username (plan G2 threat line states it; probe b row Unknown/base off/changed).
- defer (future task touching `CredentialStore`): `has_password`'s default body loads the secret through `get`; a future production wrapper that forgets the override silently loads it. Consider no default body (every impl states its lookup) — guard-related, flagged.
- accept: `deny.toml` warns `MPL-2.0` is unmatched (pre-existing allow-list entry).

## Commands run

| command                                                                                                           | exit     |
| ----------------------------------------------------------------------------------------------------------------- | -------- |
| `git fetch origin`                                                                                                | 0        |
| `git diff origin/dev...HEAD` (stat and per-path)                                                                  | 0        |
| `make x CMD="cargo nextest run -p agent --test zz_probe_011_sec --no-capture"` (probes a–h, temp file)            | 0        |
| `make x CMD="cargo nextest run -p agent --test zz_probe_011_sec --no-capture -E 'test(i_stale)'"` (probe i)       | 100 (F1) |
| `make security`                                                                                                   | 0        |
| `make x CMD="cargo tree -e normal --target aarch64-apple-darwin -i zbus / -i zvariant / -i epaint_default_fonts"` | 0        |
| `node --test scripts/tests/app-security.test.mjs`                                                                 | 0        |
| `node scripts/claims-scan.mjs`                                                                                    | 0        |
| `node scripts/test-evidence.mjs check --app app --task-doc …011-settings-window….md`                              | 0        |
