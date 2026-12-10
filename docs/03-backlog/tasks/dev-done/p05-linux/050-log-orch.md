# 050 — orchestration log

task: 050 · branch: task/050-linux-helper-transport-spike · security_sensitive: true · risk: high · started: 2026-12-10 14:25 · pr: https://github.com/ofsazib/openconnect-ui/pull/106

## Timeline

| When             | Step | Agent (model, mode) | Result                     | Duration | Log | Commit  | Note                                                                                                                                                                                    |
| ---------------- | ---- | ------------------- | -------------------------- | -------- | --- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 2026-12-10 14:25 | 0    | orchestrator        | pre-flight OK              | —        | —   |         | no PR; depends_on none; branch up to date with origin/dev; linked worktree                                                                                                              |
| 2026-12-10 14:25 | 1    | orchestrator        | status In Progress         | —        | —   |         | docs-only Spike: written by this session, no implementer/reviewer, no 6b                                                                                                                |
| 2026-12-10 14:39 | 2    | orchestrator        | prototype done             | —        | —   |         | Kiri ubuntu:24.04 + systemd 255, openconnect 9.12 (apt), ocserv fixture on Kiri docker; Tunnel up under the hardened unit; hostile shapes refused; machine, container and image deleted |
| 2026-12-10 14:39 | 2    | orchestrator        | ADR 0020 written           | —        | —   |         | docs only; claims list 57 lines cleared (050-log-claims.md); Prettier on ADR, orch log                                                                                                  |
| 2026-12-10 14:39 | 6    | orchestrator        | status In Review, archived | —        | —   |         | no review findings → lessons.md unchanged; docs-only → no 6b, human merges                                                                                                              |
| 2026-12-10 14:40 | 6    | orchestrator        | PR opened                  | —        | —   | 71c65e8 | https://github.com/ofsazib/openconnect-ui/pull/106                                                                                                                                      |
| 2026-12-10 14:40 | 7    | orchestrator        | hand-off                   | —        | —   |         | not auto-merged (docs-only; human security review + merge); total 14m+                                                                                                                  |

## Decisions

- 2026-12-10 14:25 — run level: quick — the launch message did not say `full`.
- 2026-12-10 14:25 — risk: high — from the task doc (security_sensitive Helper design).
- 2026-12-10 14:25 — docs-only task → skips the loop (ORCHESTRATION.md _Docs-only tasks skip the loop_): Scope merges only docs (ADR, spec/register/roadmap); the prototype is throwaway and not merged. No plan review, no security pass, no auto-merge; a human reviews the PR (security_sensitive).
- 2026-12-10 14:39 — prototype on Kiri, not OrbStack — the user's instruction (relayed by the coordinator session; memory `use-kiri-not-orbstack`); `docker --context kiri`, `kiri machine` only, global docker context untouched.
- 2026-12-10 14:39 — prototype findings made binding in ADR 0020: (1) `SO_PASSCRED` must be on the listener (`PassCredentials=yes`): set after accept, queued bytes arrived with no creds (pid 0, uid 65534) and were refused; (2) glibc ignores the macOS `STDBUF1=L`, so the `--printcookie` line stayed buffered until exit → stdout on a pty on Linux (`DeviceAllow` ptmx/pts); (3) `KillMode=control-group` interrupted openconnect's vpnc-script disconnect → `KillMode=mixed` with the Helper disconnecting on SIGTERM (clean in the rerun); (4) Ubuntu 24.04's openconnect is 9.12, not 9.21: `--no-system-trust`/`--servercert`/probe pin and `--external-browser` work; 053 checks the rest.
- 2026-12-10 14:39 — not exercised (ADR Known limits 3–4): the DNS path under the hardened unit (the fixture pushes no DNS); x86_64 (the Kiri machine is arm64). Both go to task 053's acceptance run.
- 2026-12-10 14:39 — register change-log row: the blank line before the 2026-12-10 row (from the task-doc commit) broke the table; removed, trailing newline added. requirements.md and the spec left unformatted by Prettier (union-merged tables, as in 046).
- 2026-12-10 14:39 — Prettier not applied to the task doc: it split the front-matter item `§Non-functional (Security, Packaging)` in two and un-indented a list continuation; the file was restored and only `adr_refs` (+0008, 0020) and `status` edited.
- 2026-12-10 14:39 — no subagents ran (docs-only), so no `050-log-usage.md` rows; totals are the orchestrator session's only.

## Related logs

- [050-log-claims.md](050-log-claims.md)
- ADR: [0020](../../../../01-technical-specs/01-architecture/decisions/0020-linux-helper-unix-socket-and-systemd.md)
