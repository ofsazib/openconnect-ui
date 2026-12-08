# 047 — review round 1 (plan re-check)

verdict: FAIL
mode: plan
pass_sha: d4d36566

Scope: the plan's _Plan fix_ (7fffc17b) for F1–F4 and N1–N3, the orchestrator's wording for F5/F6 (2a13da7f) and the §13 actionlint line (d4d36566). I also checked the lines these changes touched for anything they broke.
Full gate not run, by policy (plan mode). Not reviewed: the plan sections the fix did not touch (reviewed in round 1).

## Re-check of earlier findings

| finding | result | evidence |
| --- | --- | --- |
| F1 | fixed | R1 cites 1a877aaf and the gate. Step 6b and its Test row run `gh workflow run check.yml --ref task/047…`, check that `headSha` equals HEAD, then `watch --exit-status` and `view --json jobs`. Both jobs must succeed; if `app` is red for a reason outside the task, the result is `blocked`. The AC 5, §8 and §13 error-path rows point to the run. |
| F2 | fixed | The coverage job's first run step is now `make host-tools`. COVERAGE and G1 follow it, and the F1 run proves the whole suite under it. |
| F3 | fixed, but see F7 | C is closed (6 link constructs). K is closed: `https` and `#` are skipped, relative paths must resolve, and everything else fails. An unparsable construct fails, and there is one fixture row per kind and construct. |
| F4 | fixed | The SECTION_CONTENT table covers every §2 item, with a red test per item. The ADR path exists: `decisions/0013-ad-hoc-signing-and-homebrew-tap.md`. The brew lines match today's README. |
| F5 | fixed | Known limit 8 is in the plan, and the task doc §8/§11 carry it. |
| F6 | fixed | The task doc §2, §4c, §6 AC 3, §8, §9b and §11 match the given text. §13 has the actionlint line per R3 (d4d36566). |
| N1–N3 | folded | Profile list equality with `demo_profiles()`; no drawn text with `/Users/`, `@` or `$USER`. `png.workspace = true` is already in agent's dev-dependencies (Cargo.toml:82). The siblings row and the two G1 refused rows are added. |

## Findings

### F7 — [wording] F3's link-kind list refuses `http:`, but the generated notices table would hold `http://` repository URLs

- **Where:** `docs/03-backlog/tasks/tooling/047-log-plan.md:22` (Third-party notices row) and the F3 Test row.
- **What's wrong:** the link test scans `THIRD_PARTY_NOTICES.md` and fails every `http:` target. The
  plan's source column is the crate's `repository` field, but the plan never says whether a cell is
  a markdown link or plain text. `cargo metadata --locked --offline --filter-platform aarch64-apple-darwin`
  shows 3 packages with `http://` repositories: `dispatch` (`http://github.com/SSheldon/rust-dispatch`)
  and `quick-error` (two versions, `http://github.com/tailhook/quick-error`). The other 275 are
  `https`, and 5 have no repository. If those crates are in the shipped closure and the cell is a
  markdown link, the real-repo link test goes red.
- **Fix (plan text):** in line 22, change
  `columns crate, version, licence, source (\`repository\`, else \`https://crates.io/crates/<name>\`).`
  to
  `columns crate, version, licence, source (\`repository\`, else \`https://crates.io/crates/<name>\`); every cell is plain text, never a markdown link or HTML (GitHub autolinks bare URLs), so the F3 scanner sees no link construct in the generated table (some crates' repository is http://, e.g. dispatch, quick-error).`

| shape | result |
| --- | --- |
| `repository` = `https://…` (275) | resolved by both renderings |
| `repository` = `http://…` (3) | fails K if rendered as a link |
| `repository` null (5) | crates.io fallback (https) |
| `repository` = `git://` / `git+https://` | not seen; plain text makes it moot |
| `license_file`-only cell text | plain text, no construct |

## Notes

- None.

## Commands run

| command | exit |
| --- | --- |
| git pull --ff-only origin task/047-open-source-readiness | 0 |
| git log --oneline -5 | 0 |
| git diff 4b75bb55 d4d36566 -- 047-log-plan.md 047-open-source-readiness.md | 0 |
| grep README.md (brew lines); ls decisions/ (0013); grep crates/agent/Cargo.toml (png) | 0 |
| cargo metadata --format-version 1 --locked --offline --filter-platform aarch64-apple-darwin (repository schemes) | 0 |
