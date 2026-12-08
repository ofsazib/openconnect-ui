# 047 — implementer round 1b (scope change KF-017, KF-018)

run: quick · risk: normal · mode: build · resume: 3c1a699c · plan: `047-log-plan.md` (addendum _scope change_)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `cargo update -p serde_json --precise 1.0.157` | 0 (1.0.154 → 1.0.157) | 1406a8c7 + uncommitted |
| `cargo update --manifest-path crates/it/Cargo.toml -p agent -p ocui-core` | 0 (0.1.3 → 0.1.4, 2 packages only) | 1406a8c7 + uncommitted |
| `cargo update --manifest-path crates/it/Cargo.toml -p serde_json --precise 1.0.157` | 0 | 1406a8c7 + uncommitted |
| `node scripts/third-party-notices.mjs` (regenerate: one cell, `serde_json` 1.0.157) | 0 | 1406a8c7 + uncommitted |
| `make security-db` | 0 (was 2 on KF-018) | 1406a8c7 + uncommitted |
| `make security` | 2: only `cargo audit`, `cargo audit (crates/it)`, `cargo deny`, `cargo deny (crates/it)` on `pin-project-lite` 0.2.18 `yanked` (KF-019); no RUSTSEC-2026-0649 / 0650; `bans ok, licenses ok, sources ok`; gitleaks, osv-scanner (`No issues found`), semgrep pass | 1406a8c7 + uncommitted (= lock content of acb4397f) |
| `make x CMD="cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --manifest-path crates/it/Cargo.toml --all-targets --locked && node --test scripts/tests/third-party-notices.test.mjs"` | 0 (notices 9/9) | 1406a8c7 + uncommitted |
| `node scripts/merge-recheck.mjs --pre-review` | 0 `merge-dev`: origin/dev at 8788105c (task 045.04) changed `crates/agent/src/ui/popover_view.rs`, `crates/core/src/popover/{mod,tests}.rs`, `crates/core/src/ui_model/{card_tests,mod,text,view}.rs` | 1406a8c7 |
| `node scripts/claims-scan.mjs` | 0 (new lines: the two `Closed by 047` notes, cleared below) | 5a1a428a |

Files edited: `Cargo.lock`, `crates/it/Cargo.lock`, `THIRD_PARTY_NOTICES.md`, `docs/03-backlog/known-failures.md`, `docs/03-backlog/tasks/tooling/047-log-plan.md` (2 Test rows, addendum).

## Not run

| what | why |
| --- | --- |
| README screenshot re-render, demo-data test, README / user-guide popover text check | `merge-dev`: 045.04 (on `origin/dev`, not yet merged here) changes the popover again; re-rendering before the merge would be stale |
| Step 6b dispatched `check.yml` run | `merge-dev` (final runs on the merged HEAD); and `app` would still be red: `make check` → `security` fails on KF-019 |
| `make security` exit 0 | KF-019 (`pin-project-lite` 0.2.18 yanked), same lock line on `origin/dev`, outside the approved scope |
| preflight, test-related, `make check` | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| KF-017 serde_json advisory | vulnerable crate version in a lock file | every tracked lock: `Cargo.lock`, `crates/it/Cargo.lock`, `crates/test-support/tests/fixtures/g5-shapes/Cargo.lock` (no `serde_json`) | both bumped; `make security` shows neither id |
| KF-018 stale workspace versions | lock file behind the workspace version | `crates/it/Cargo.lock` (`agent`, `ocui-core`); `Cargo.lock` already 0.1.4 | `make security-db` exit 0 |
| notices drift from the lock bump | generated file over the lock | `THIRD_PARTY_NOTICES.md` | regenerated; `the real notices are current` pass |

## Notes

| line | cleared by |
| --- | --- |
| `known-failures.md` KF-017: neither id reported any more | `make security` output above (no RUSTSEC-2026-0649 / 0650; osv `No issues found`) |
| `known-failures.md` KF-018: `make security-db` exits 0 | `make security-db` row above |
| For the orchestrator | 1) merge `origin/dev` (8788105c): expect a conflict on the KF-017 row of `known-failures.md` — this branch's row already carries dev's RUSTSEC-2026-0650 wording, take ours. 2) KF-019 (new, `needed`): `pin-project-lite` 0.2.18 yanked in both locks; `cargo update -p pin-project-lite` (and with `--manifest-path crates/it/Cargo.toml`) → 0.2.19 is a one-line fix per lock; it keeps `check.yml`'s `app` job red, so the F1 gate cannot pass without a decision to fold it into 047 (or fix it first on `dev`). 3) after the merge: re-render the 4 screenshots, rerun `screenshot_data_is_the_demo_profile_only`, recheck README / user-guide popover text, then Step 6b. |
| Id note | `047-log-imp-r1.md` used the swapped ids (its KF-017 = dev's KF-018); this log uses dev's |
