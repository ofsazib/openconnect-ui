# 030 — implementer round 5

run: quick · mode: fix · size: small · code SHA 7d94db8

## Commands run

| command                                                                                                                                                                                                                                                                   | exit                          | SHA                                       |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- | ----------------------------------------- |
| `make x CMD="cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo nextest run --no-fail-fast -p helper -E 'test(/signature_tests\|cli::tests\|connection/) \| binary(subscribe_e2e) \| binary(hostile)'"` | 0 (68/68)                     | 7d94db8 code (run on the committed tree)  |
| T50 red per new entry: temp impl added in `subscriber`, `make x CMD="cargo check -p helper --message-format short"`, reverted (script `/tmp/red030.py`)                                                                                                                   | 101 each (E0283), table below | uncommitted, reverted (`cmp` with backup) |
| `node scripts/merge-recheck.mjs --pre-review`                                                                                                                                                                                                                             | `continue`                    | 7d94db8                                   |
| `make security`                                                                                                                                                                                                                                                           | 0 (all scanners passed)       | 7d94db8                                   |

Files edited: `crates/helper/src/server/connection.rs` (`assert_no_socket_handle!`, module doc), `030-log-plan.md` (G1, Fix Round 4 rows / prose / S11 / Doc fixes / Self-review, Known limit 11, `## Fix Round 5`).

| T50 entry (temp impl on `Reader` unless named)                     | result                |
| ------------------------------------------------------------------ | --------------------- |
| control: `AsRef<tokio UnixStream>` (round 4)                       | build fails E0283     |
| `AsMut` / `Borrow` / `BorrowMut`* / `Into`** of tokio `UnixStream` | 4 × build fails E0283 |
| same four of `OwnedReadHalf`                                       | 4 × E0283             |
| same four of `OwnedWriteHalf`                                      | 4 × E0283             |
| same four of std `UnixStream`                                      | 4 × E0283             |
| `AsRef`, and the same four, of `OwnedFd`                           | 5 × E0283             |
| `IntoRawFd`                                                        | E0283                 |
| `Writer`: `AsMut<OwnedWriteHalf>`, `IntoRawFd`                     | 2 × E0283             |
| control: no new impl                                               | builds                |

\* `BorrowMut<X>` needs `Borrow<X>`: run with the `Borrow<X>` entry removed from the list, so only `BorrowMut<X>` can fail it. \*\* through `impl From<Reader> for X`.

## Not run

| what                                               | why                                         |
| -------------------------------------------------- | ------------------------------------------- |
| `make test` (writing run), preflight, test-related | run level quick                             |
| inherent accessor / `From<&Reader> for BorrowedFd` | not caught by T50 by design; Known limit 11 |

## Class sweep

| finding | class                                        | siblings checked                                                                                          | fixed / tested                                                                                 |
| ------- | -------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| r4 F1   | stated regression check wider than the check | review's 6 shapes; `AsRef`/`AsMut`/`Borrow`/`BorrowMut`/`Into` × 5 handle types; `IntoRawFd`; both halves | 22 entries added, red each; inherent / `&Reader` / other in-module routes → KL11 (review only) |

## Notes

| line                                                                                                                 | cleared by                      |
| -------------------------------------------------------------------------------------------------------------------- | ------------------------------- |
| `subscriber` doc: the assertions fail the build if either type gains one of the named traits; check only those names | red table above; KL11           |
| KL11: inherent accessor, impl on `&Reader`/`&Writer`, other in-module route caught only in review                    | stated limit (review r4 probes) |

| note for the orchestrator                                                                                                                                                                                   |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Task doc §8 Known limit 11 (lines 152-156): replace with the plan's Known limit 11 verbatim (plan `## Fix Round 5` Doc fixes row). README and app.md:105 name no assertion and no "closed" list: no change. |
