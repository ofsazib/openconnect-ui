# Known failures on `dev`

Tests and checks that already fail on `origin/dev`, so a task that meets one doesn't
triage it again (`.claude/AGENT-RULES.md` → _Known failures_). Each row needs a tracking task;
the orchestrator creates the missing ones at hand-off. Delete the row in the change that fixes it.

| Id | Test or check | Component | First seen (task, date) | Tracking task | Note |
| --- | --- | --- | --- | --- | --- |
| KF-001 | `agent::ping_helper_cli ping_refuses_bad_replies` (case "refused before reading anything": the agent times out after 5 s instead of reporting `PeerRejected`) | app (agent) | 006, 2026-11-26 | needed | Intermittent: 2/10 runs fail at `origin/dev` (1bb3ecc) and 2/10 on the 006 branch on this host; passes alone most runs. Likely a race between the fake server's `shutdown(Both)` and the agent's `Hello` write. |
