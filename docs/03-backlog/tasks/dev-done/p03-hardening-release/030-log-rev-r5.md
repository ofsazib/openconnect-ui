verdict: PASS (scoped)
mode: scoped
pass_sha: f2a8020122d55c154e782b5152dd0870fbd83c25

# 030 — review, round 5 (scoped, run: quick)

Full gate not run, by policy; run level quick: no test-related, no preflight, no baseline.
Scope: r4 F1 (`030-log-rev-r4.md`), judged against the human's pick "narrow claim + limit".
Read: `030-log-imp-r5.md`, plan `## Fix Round 5` and the rows it edits, task doc §8 KL11,
`git diff d4fc894 HEAD` (7d94db8 code; f94daeb, f2a8020 docs).

## 4.0 reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## Tests run

| run                                                                                                                            | result                      |
| ------------------------------------------------------------------------------------------------------------------------------ | --------------------------- |
| `cargo fmt --all -- --check`; `cargo clippy -p helper --all-targets --all-features --locked -- -D warnings`                    | 0; 0 (T50 green: it builds) |
| `cargo nextest run -p helper -E 'test(/signature_tests\|cli::tests\|connection/) \| binary(subscribe_e2e) \| binary(hostile)'` | 68/68 pass                  |
| 4.2 test-related                                                                                                               | not run: run level quick    |

The code diff is limited to the `subscriber` module doc and `assert_no_socket_handle!`. No other
code line changed.

## Earlier findings by id

| id    | result                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| ----- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r4 F1 | fixed per the human's pick. (1) The list has 31 entries, one per named trait, applied to both `Reader` and `Writer`. It covers the 4 trait-shaped r4 shapes: `AsMut<OwnedReadHalf>`, `Borrow<OwnedReadHalf>`, `IntoRawFd`, and `Into<OwnedReadHalf>` (via `From<Reader>`). The other 2 shapes (inherent accessor, `From<&Reader> for BorrowedFd`) can't be caught by a trait and are in KL11. (2) The claims are narrowed in the `connection.rs` module doc (:152-156), plan G1 (:87, "it checks only those names"), the Fix Round 4 class row, prose (:453-455), S11 (:472), the Doc fixes row, Self-review row 1 (:515) and the Fix Round 5 rows. No "closed list" / "keeps the trait list closed" text is left for T50. README and app.md:105 don't name the assertion. (3) KL11 in task doc §8 (f94daeb) and in the plan both say that an inherent accessor, an impl on `&Reader`/`&Writer` (e.g. `From<&Reader> for BorrowedFd`), or any other way back to the socket inside `subscriber` is caught only in review |

## Probes

A scratch crate in `/tmp` held the macro block extracted verbatim from `connection.rs` at
f2a8020 (tokio 1.54.1, offline) and one temp impl per row (`cargo check`).

| shape                                                                                                                                   | Reader                                         | Writer                |
| --------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- | --------------------- |
| control: no new impl                                                                                                                    | builds                                         | builds                |
| `AsRef`, `AsMut`, `Borrow`, `Into` × {tokio `UnixStream`, `OwnedReadHalf`, `OwnedWriteHalf`, std `UnixStream`, `OwnedFd`} (20 per type) | 20/20 fail E0283                               | 20/20 fail E0283      |
| `BorrowMut<X>` × 5, with the `Borrow<X>` entry removed so only `BorrowMut<X>` can fire                                                  | 5/5 fail E0283                                 | 5/5 fail E0283        |
| `AsFd`, `AsRawFd`, `IntoRawFd`, `Deref`, `AsyncWrite`, `io::Write`                                                                      | 6/6 fail E0283                                 | 6/6 fail E0283        |
| isolation: each of the 26 non-`BorrowMut` rows with its own entry removed from the list                                                 | 26/26 build (each entry is the one that fires) | —                     |
| inherent `fn inner(&self) -> &OwnedReadHalf`                                                                                            | builds (KL11, stated)                          | builds (KL11, stated) |
| `From<&T> for BorrowedFd`                                                                                                               | builds (KL11, stated)                          | builds (KL11, stated) |

All 31 entries really fail the build. The two shapes that pass are the ones KL11 now states.

## Not reviewed (scoped)

- Everything outside r4 F1: earlier rounds' findings stand as `030-log-rev-r4.md` left them (S12,
  KL10, KL11's by-number descriptor case, and the r3 F1 construction were confirmed there); test-related
  (run level quick); `make security` was not rerun (no dependency or non-doc change since r4's run
  besides the macro).

## Non-blocking notes

- accept: T50 is a named-trait deny-list. The real fence is field privacy in `subscriber`, and
  anything else is caught only in review (KL11, human's pick). No permanent compile-fail harness
  (it would need trybuild, a new dependency). The red checks are hand-run (imp-r5, this log).

## Commands run

| command                                                                                                     | exit              |
| ----------------------------------------------------------------------------------------------------------- | ----------------- |
| `git fetch origin`; `git log`; `git diff d4fc894 HEAD` (stat, code, plan, task doc)                         | 0                 |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>`                                      | 1 (reuse: no)     |
| `cargo fmt --all -- --check`; `cargo clippy -p helper --all-targets --all-features --locked -- -D warnings` | 0; 0              |
| `cargo nextest run --no-fail-fast -p helper -E '…'`                                                         | 0 (68/68)         |
| scratch crate `/tmp/rev5_030`, `cargo check --offline` × 93                                                 | as table; removed |
