verdict: PASS
mode: plan
pass_sha: 4df0b60 (plan fix 89b4e4f; orchestrator wording 1397278; 4334e00/4df0b60 touch only orch and usage logs)

# 031 — plan review re-check (scope: F1–F5 fixed in 89b4e4f; F5-T83, F6–F9 wording in 1397278)

Re-check of `031-log-plan.md` → _Plan fix_ and the lines it changed against `031-log-rev-r1-plan-b.md`.
Plan mode: no code, tests or probes; branch pulled (up to date with origin, clean tree).
`packaging/bundled-imports.txt` is a planned file (D9), not yet committed: expected at plan stage.

## Re-check

| finding                     | landed?                                                                    | where                                                                                                                                                                                                            |
| --------------------------- | -------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 KLs 14, 15               | yes                                                                        | plan KL14–15 verbatim; Doc fixes row 6 (task §8 items 14, 15), row 26 (029 §8), row 27 (threat-model after :44 and :57)                                                                                          |
| F2 exec family              | yes                                                                        | P11; D9 two closed lists + (file, symbol) allow-list with target source per row; G5; T66 `_posix_spawn`/`_system`/`_popen`/listed `_execl`/unlisted `_execve`; Siblings row; KL5 `remote`, KL16; rows 15, 27, 28 |
| F3 path / name kinds        | yes                                                                        | D3 system kind (no `.`/`..`/empty, under `/usr/lib/` or `/System/`), `LibName`, ≤ 253; G4 same after rewrite; T61 3 rows; T67 framework, `.so`, 128/129, 253/254                                                 |
| F4 swap states              | yes                                                                        | D4 closed list of 7 destination states (`fstatat(AT_SYMLINK_NOFOLLOW)` under the `<id>` fd); T43 one row each                                                                                                    |
| F5 AC5 rows                 | yes                                                                        | T70/T71 run `install_copy` then the installed `bin/openconnect`, bundle tree deleted                                                                                                                             |
| F5 T83 wording              | yes, as written                                                            | plan T83 row                                                                                                                                                                                                     |
| F6 KL numbering             | yes, as written (+ items 14–16 and the item 7 `remote` edit the fix added) | row 6; row 7 "Known limit 7"                                                                                                                                                                                     |
| F7 ADR bullet + frontmatter | yes, as written                                                            | rows 8, 14b                                                                                                                                                                                                      |
| F8 missing sites            | yes, as written                                                            | rows 14c (§1), 14d/14e (§4c), 14f (app.md:187), 14g (requirements open question 7; interface spec :96 → H6)                                                                                                      |
| F9 row 9                    | yes, as written                                                            | row 9                                                                                                                                                                                                            |
| anything the change broke   | no blocking breakage                                                       | see N1, N2                                                                                                                                                                                                       |

## Open item: libopenconnect `_execv` / `_posix_spawn` call sites checked against 9.21 source at build

Acceptable as a build-time check. The guard that runs in code is the `nm -u` symbol allow-list (G5),
a parsed check of the tool's output. The source reading is only the evidence for each allow-list row's
"target comes from" column. In 9.21 the known call sites are the `--script` shell, CSD / HIP
(`--csd-wrapper`), `--external-browser` and `--script-tun`/background fork, all gated by flags
`args::build` never emits. The impl log must record each call site as `file:line | target source | flag`.
One condition (N1): a call site whose target is not gated only by such a flag must not quietly become
a Known limit.

## Non-blocking notes (wording; apply before or during the build)

- N1 [wording] plan D9 → in "a call site whose target does not come from such a flag becomes a Known limit", change "becomes a Known limit" to: "(for example a program or path the server sends) stops the build: the implementer asks the orchestrator for a human ruling; it does not become a Known limit by default". Reason: if the server could make the root Helper exec something, that is a security issue to escalate, not a limit to write down quietly.
- N2 [wording] Doc fixes row 5: the "new" column → "superseded by row 28 (do not apply)". Rows 5 and 28 both edit the same §2 bullet, so applying both would double-apply.
- H1–H6 rulings unchanged from round 1: none blocks the build; H5's `--servercert` question is carried in the plan.

## Commands run

| command                                                                                  | exit |
| ---------------------------------------------------------------------------------------- | ---- |
| git fetch origin; git pull --ff-only (up to date at 4df0b60)                             | 0    |
| git log / git show --stat 1397278 89b4e4f 4334e00 4df0b60 / git diff 8b3c107 HEAD --stat | 0    |
| sed / grep over 031-log-plan.md, 029 doc, threat-model.md                                | 0    |
| ls packaging/bundled-imports.txt (absent: planned file)                                  | 1    |
