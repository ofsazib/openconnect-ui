# 033 — implementation log, round 3

run: quick · mode: fix (small) · result: green · last code commit 0e1440c (test only)

## Commands run

| command                                                                                                                                                          | exit            | SHA                                                                    |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- | ---------------------------------------------------------------------- |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core --all-targets -- -D warnings && cargo nextest run -p ocui-core --test import_cmdline"` (18/18) | 0               | 0e1440c (test file uncommitted at run, committed unchanged as 0e1440c) |
| mutation: `"…"` arm `Some(q) => value_char(w, q)?` → `w.push(q)`, then `cargo nextest run -p ocui-core --test import_cmdline -E 'test(every_ascii)'`; reverted   | 100 (T39 fails) | 0e1440c                                                                |

Files edited: `crates/core/tests/import_cmdline.rs` (T39); `033-log-plan.md` (T39 row, _Fix Round 3_).

## Not run

| what                                 | why                                                                                            |
| ------------------------------------ | ---------------------------------------------------------------------------------------------- |
| preflight, test-related, `make test` | run level quick                                                                                |
| `make security`                      | no code or dependency change since 0eec67b (exit 0 there, `033-log-imp-r2.md`); test file only |

## Class sweep

| finding | class                                                                         | siblings checked                                                           | fixed / tested                                                          |
| ------- | ----------------------------------------------------------------------------- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| r2 F1   | a guard dimension (quoting context) without its row in the guard's test table | unquoted, `'…'`, `\`-escaped, `"…"`, `\` inside `"…"`, line break, comment | `"…"` and `\` inside `"…"` added to T39; others already rows (T39, T38) |

## Notes

| line                                                                                                                      | cleared by                                                                                                                                                 |
| ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cmdline.rs` module doc P2 / task KL3: `'…'` and `"…"` quoted text and `\`-escaped characters hold no `\|`, `;`, `<`, `>` | T39: every printable ASCII char unquoted, single-quoted, `\`-escaped, double-quoted and `\`-escaped inside `"…"` (test-defined lists); T38 for line breaks |
