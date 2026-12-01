# 040 — development plan

run: quick · round 1 · mode: build · plan review: no

## Architecture & Design

- Lockfile-only change: `Cargo.lock` (root workspace) and `crates/it/Cargo.lock` (its own workspace, ADR 0003) move `sha2` from the yanked `0.11.2` to `0.11.3`.
- crates.io index (`index.crates.io/sh/a2/sha2`, read 2026-12-01): `0.11.2` yanked, `0.11.3` not yanked; `0.11.3` is the newest 0.11.x release. The root `Cargo.toml` requirement `sha2 = "0.11.2"` (caret) already accepts `0.11.3`, so no manifest edit; §8's fallback (pin another version) does not fire.
- Command: `cargo update -p sha2 --precise 0.11.3` in each workspace; nothing else in either lockfile may change (Out of Scope: other upgrades).
- `deny.toml` / audit config: no exception for the yank exists (`grep -n 'sha2\|yank' deny.toml osv-scanner.toml` → only `yanked = "deny"`), so nothing to remove.
- `sha2` users (direct): `ocui-core` (`totp::code_at`, SHA-256/512 HMAC, task 019), `helper` (`platform::copy_install`, `platform::copy_check`, task 031 manifest), `ocui-test-support` (`FakeDir` manifest, task 031). No module, thread or IPC change.

## Guards

N/A — no guard added or changed.

## Test Table

| source | test | status |
| --- | --- | --- |
| AC 1, §13 line 1 | `make security` exit 0 (red on `dev`: exit 2, `error[yanked]` sha2 0.11.2 in both lockfiles) | pass |
| AC 2 | `make security` output has no `yanked` line for either lockfile (cargo audit + cargo deny, root and crates/it) | pass |
| AC 3, §13 line 2, §9b (019 TOTP) | `make x CMD="cargo nextest run -p ocui-core totp"` (RFC 6238 vectors for SHA-1/256/512) | planned — not run: test command denied by the session permission classifier |
| AC 3, §13 line 2, §9b (031 manifest) | `make x CMD="cargo nextest run -p helper copy_"` (copy_install / copy_check hash the manifest with sha2) and `-p ocui-core copy` (manifest parse) | planned — not run: test command denied by the session permission classifier |
| §8 no compatible non-yanked release | N/A — 0.11.3 exists and is not yanked (index read above) | N/A — fallback not needed |
| §8b | N/A — task doc marks N/A | N/A — not security_sensitive or data_loss |
| §13 line 3 | N/A — task doc marks N/A | N/A — lockfile only |
| lockfile diff only sha2 | `git diff --stat` + `git diff Cargo.lock crates/it/Cargo.lock` shows only the sha2 version/checksum lines | pass |

## Threat & Probe Matrix

| probe | expected |
| --- | --- |
| `cargo update` pulls other crates | `--precise` on `-p sha2` only; diff shows only sha2 entries |
| crates/it lockfile left on 0.11.2 | `make security` (crates/it audit/deny) fails; updated in the same commit |
| sha2 0.11.3 changes digest output | TOTP RFC vectors and manifest tests fail; run them |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `crates/it/Cargo.lock` | second lockfile with sha2 0.11.2 | yes | AC 1 / AC 2 rows |

## Outbound order

N/A — no outbound call or job.

## Known limits

- none

## Doc fixes

none — `grep -rn "0.11.2" docs README.md crates --include=*.md` finds no doc naming the sha2 version.

## Step-by-Step Instructions

1. `make x CMD="cargo update -p sha2 --precise 0.11.3"` (root).
2. `make x CMD="cargo update --manifest-path crates/it/Cargo.toml -p sha2 --precise 0.11.3"`.
3. Check `git diff` is limited to sha2's version and checksum.
4. Commit `fix(deps): update yanked sha2 0.11.2 to 0.11.3 (task 040)`.
5. Run the tests in the Test table, then `make security`, on the clean tree.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | N/A — no guard | — |
| 2 Kinds | N/A — no selection rule | — |
| 3 Locks | N/A — no lock | — |
| 4 Tests | pass | every AC, §8, §9b, §13 line has a row above |
| 5 Known limits | pass | none; §8 fallback not needed (0.11.3 not yanked) |
| 6 Siblings | pass | `grep -n 'name = "sha2"' Cargo.lock crates/it/Cargo.lock` → both lockfiles; both in scope |
| 7 Doc fixes | pass | `grep -rn "0.11.2" docs README.md` → no sha2 version cited |
| 8 Outbound order | N/A — none | — |
| 9 Stale text | pass | no open decision or old round |
