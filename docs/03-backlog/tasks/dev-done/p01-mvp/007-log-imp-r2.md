# 007 — implementation log, round 2 (fix, small)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo nextest run -p helper --test subscribe_e2e --stress-count 10 -E 'test(never_reading_subscribers_leave)'"` | 0 (10/10) | 17ec9d6 parent + uncommitted |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | 17ec9d6 |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run --workspace -E 'package(ocui-core) \| package(helper) \| package(ocui-test-support)'"` | 0 (327/327) | 17ec9d6 (clean tree) |

| files edited |
| --- |
| `crates/helper/tests/subscribe_e2e.rs` (T43, `read_to_eof`, `whole_frames`) |
| `docs/03-backlog/tasks/p01-mvp/007-log-plan.md` (Test table row T43, `## Fix Round 2`) |

## Not run

| what | why |
| --- | --- |
| `make test` (writing run, evidence report) | blocked by the run-level guard at `quick` (expected) |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r1 F1 | a §13 line with two clauses where the test covers one | §13-5 lagging clause (T34 asserts reader + `Status`); AC6 (T34, T43); T33, T35 (slot assertions only, by design) | T43 added |
| r1 F2 | verification blocked by the environment | — | final run above, 327/327 |

## Notes

| line | cleared by |
| --- | --- |
| T43 doc "reader gets every event in order, `Status` answers meanwhile, stuck ones closed" | T43 assertions (1000 in order; mid-stream and final `Status`; each stuck stream EOF within `WAIT`, whole frames = `Connecting` + strict prefix + at most a final `Lagged`) |

| note for the orchestrator |
| --- |
| A stuck stream's last frame can be cut where the write deadline stops `write_all`; T43 drops a cut trailing frame (`whole_frames`) and asserts EOF. No code change. |
