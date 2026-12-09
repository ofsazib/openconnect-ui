verdict: FAIL
mode: security
pass_sha: 209c68d7

# 049 — review round 1, security pass

Scope (reviewer-rare _Security pass_): steps 1–2, 4b probes, checks h, i, k on the security surface
(pinned actions / allow-list, permissions, cache scope from pull_request, schedule reach, TAP_TOKEN,
the tap checkout on actions/checkout v7.0.1). 4.0–4.2 and checks a–g are the normal review's.
run: quick: no preflight, no baseline, no test-related. Full gate not run, by policy.

## Findings (most severe first)

### F1 (low) — release.yml `on` refusal message omits the required schedule

- `scripts/release/workflow-lint.mjs:412`: when `doc.on` differs from `ON` the lint says
  `the trigger must be exactly push of tags v* and of branch main, and workflow_dispatch (no inputs)`.
  `ON` now also requires `schedule: [{cron: "37 4 * * 1,4"}]`, so the message is a false absolute
  claim: removing the schedule is refused with a message saying the file already has the exact set.
- Reproduced: probe "release schedule removed" (mutated copy of release.yml, lint exit 1) prints that
  message; same for "extra cron" and "cron changed".
- Fixed looks like: message names the schedule, e.g. `the trigger must be exactly push of tags v* and
of branch main, workflow_dispatch (no inputs) and the schedule cron "37 4 * * 1,4"`; update the
  full-string assertion at `scripts/tests/release-workflow.test.mjs:76` (so not a pure wording fix).
- Class: a guard's refusal message must state the rule the guard enforces.

| shape                                                                                               | result                                  |
| --------------------------------------------------------------------------------------------------- | --------------------------------------- |
| schedule removed                                                                                    | refused, message omits schedule (wrong) |
| second cron added                                                                                   | refused, message omits schedule (wrong) |
| cron changed to `* * * * *`                                                                         | refused, message omits schedule (wrong) |
| `pull_request` added (existing test row)                                                            | refused, message omits schedule (wrong) |
| other trigger-set texts (grep release.md, lint header, check.yml / DRIFT messages, tag-check usage) | correct                                 |

## Probes (4b)

Mutation harness: each workflow parsed with the lint's Psych call to JSON, mutated, written back as
`.yml` (JSON is YAML) into a fresh dir, `node scripts/release/workflow-lint.mjs <dir>`.

| probe                                                                                                                                                                                                            | result                                                                                                             |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| real files                                                                                                                                                                                                       | exit 0, `3 files ok`                                                                                               |
| app / coverage `save-if: true`, save-if removed, save-if `                                                                                                                                                       |                                                                                                                    | pull_request` | refused (APP / COVERAGE path named) |
| app `fallback: cargo-binstall`, fallback removed (default binstall), `checksum: false`, literal tool list                                                                                                        | refused                                                                                                            |
| taiki at another SHA, `@v2`, case-variant owner `Taiki-E`                                                                                                                                                        | refused                                                                                                            |
| checkout upper-case SHA; v4.4.0 in brew-drift; v4.4.0 in release verify                                                                                                                                          | refused                                                                                                            |
| taiki in release `build`; taiki in brew-drift                                                                                                                                                                    | refused                                                                                                            |
| third check.yml job with rust-cache / actions/cache/save / `docker://`                                                                                                                                           | refused (not in PINS for that file)                                                                                |
| app `permissions` contents write / actions write; top-level write-all / contents write / removed                                                                                                                 | refused                                                                                                            |
| step / job `continue-on-error`, job `env`, job-level `uses` in app                                                                                                                                               | refused                                                                                                            |
| check.yml `pull_request_target`, push to main, top-level `env`, top-level `defaults`                                                                                                                             | refused                                                                                                            |
| release: extra cron, cron changed, schedule removed                                                                                                                                                              | refused (F1: message)                                                                                              |
| release: dry-cask `if` + schedule; cask / tap / install-test `if: always()`; publish `if` removed; dry-install-test needs w/o dry-cask                                                                           | refused                                                                                                            |
| release: build `contents: write`                                                                                                                                                                                 | refused                                                                                                            |
| TAP_TOKEN in build env / scan env / dry-cask checkout `with.token`                                                                                                                                               | refused (secrets context / push-main reaches TAP_TOKEN job)                                                        |
| tap checkout `persist-credentials: false` / extra `ref` / repository changed / `github.token`                                                                                                                    | refused                                                                                                            |
| rust-cache other SHA in release build; `./` local action in build                                                                                                                                                | refused                                                                                                            |
| new workflow: schedule + rust-cache; pull_request + cache/save                                                                                                                                                   | refused                                                                                                            |
| ci-tools.mjs: `0.22.1; curl x`, `0.9.2,evil@1.0.0`, duplicate key, `export K=V`, `K = V`, `tools=evil@1.0.0` line, `latest`, trailing space, CRLF, junk line                                                     | exit 1 each (no value reaches `$GITHUB_OUTPUT` unparsed)                                                           |
| ci-tools.mjs job `evil`, `__proto__`, `toString`                                                                                                                                                                 | exit 2                                                                                                             |
| tag-check verify `schedule` on main                                                                                                                                                                              | exit 0                                                                                                             |
| tag-check verify `schedule` on dev, a tag, `refs/heads/main/`, `refs/heads/mainx`, empty                                                                                                                         | exit 2                                                                                                             |
| tag-check verify event `Schedule`, `schedule_x`, `pull_request`, `workflow_run`                                                                                                                                  | exit 2                                                                                                             |
| pinned SHAs vs upstream tags (`gh api git/ref/tags`, annotated tags dereferenced): checkout v7.0.1, taiki-e v2.90.16, rust-cache v2.9.3, codecov v7.1.1, upload v7.0.2, download v8.0.2, cache v6.1.0            | all equal (no impostor / fork-network commit)                                                                      |
| taiki-e action.yml @ba5e746: composite; `checksum` default true; `DEFAULT_GITHUB_TOKEN` only when fallback is cargo-binstall (so empty here); refuses `BASH_FUNC_` env                                           | holds                                                                                                              |
| checkout action.yml @3d3c42e: node24, `persist-credentials` default true; src `git-auth-helper.ts` writes the token to a `$RUNNER_TEMP` file included by `includeIf.gitdir:<workdir>/.git` of the `tap` checkout | holds; first live use on the next tag (plan Known limit 11)                                                        |
| default branch (`gh api`)                                                                                                                                                                                        | `main` (schedule runs there; check.yml never saves in main's scope; dev's rust cache unreachable from main / tags) |
| brew-cache class for a scheduled run (GITHUB_REF refs/heads/main)                                                                                                                                                | `trusted`, main scope (keep-warm saves on a miss)                                                                  |

## Checks h, i, k

- h: `make security` on the branch: exit 0 (`all scanners passed`). No new secret; TAP_TOKEN only in
  `tap` (probed); no job's permissions widened (app inherits top-level `contents: read`; app's checkout
  gained `persist-credentials: false`). No app code, so no Keychain / Helper invariant touched.
- i: claims on the security surface walked against the impl log's `line | cleared by`; F1 is the one
  false claim found.
- k: F1 is a normal finding (needs a test string change), low.

## Notes (non-blocking)

- accept (flag: wait/concurrency): the schedule joins concurrency group `release-refs/heads/main`
  with the push-main run (cancel-in-progress false; GitHub keeps one pending run per group), so a
  scheduled run queued while a main run is running replaces a pending push-main run and cancels it,
  and with it that commit's pre-tag dry-install-test. Visible (step 4 waits for the push run to be green),
  but docs/release.md step 4 doesn't say what to do with a cancelled run (dispatch the dry run on
  `main`). §13's "concurrency groups unchanged" is true of the group key only. Suggest one sentence in
  step 4; else defer.
- accept (flag: secret): the tap job's TAP_TOKEN checkout on v7.0.1 keeps its credential in a
  `$RUNNER_TEMP` file instead of `.git/config`; same job-local exposure as v4; first exercised on v0.1.5
  (Known limit 11, PR human-review note).

## Commands run

| command                                                                                      | exit                               |
| -------------------------------------------------------------------------------------------- | ---------------------------------- |
| `git fetch origin`                                                                           | 0                                  |
| `git diff --stat origin/dev...HEAD`, `git diff origin/dev...HEAD -- <paths>`                 | 0                                  |
| `node scripts/release/workflow-lint.mjs .github/workflows`                                   | 0                                  |
| `gh api repos/<owner>/<action>/git/ref/tags/<tag>` (7 actions) + `git/tags/<sha>` (2)        | 0                                  |
| `gh api repos/taiki-e/install-action/contents/action.yml?ref=ba5e746…`                       | 0                                  |
| `gh api repos/actions/checkout/contents/{action.yml,src/git-auth-helper.ts}?ref=3d3c42e…`    | 0                                  |
| `gh api repos/ofsazib/openconnect-ui` (default branch, visibility)                           | 0                                  |
| `node /tmp/rev049/probe.mjs scripts/release/workflow-lint.mjs` (53 mutations)                | 0                                  |
| `node scripts/ci-tools.mjs app                                                               | coverage [<tmp file>]` (14 shapes) | 0/1/2 as listed |
| `node scripts/release/tag-check.mjs verify --event … --ref … --main origin/main` (10 shapes) | 0/2 as listed                      |
| `make security`                                                                              | 0                                  |
