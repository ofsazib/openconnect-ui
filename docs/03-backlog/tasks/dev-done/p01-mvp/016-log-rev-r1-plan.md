verdict: FAIL
mode: plan
pass_sha: 25713728da9f7c1ca85789dca889aa09c23f36bf

# 016 — plan review, round 1

Reviewed: `016-log-plan.md` at 2571372 against the task doc, `spec_refs` (requirements v1
§Build and test, tech spec §8, ADR 0003), NFR-TEST-002, `general.md` → _Claims and guards_.
No build, tests or probes (plan mode). I also ran targeted read-only greps to check the facts
the rulings rest on (root `Cargo.toml` members, `--workspace` uses, `CFBundleExecutable`, the
pinned path, `TunnelState`/`Reply` variants, the Helper peer policy). These are listed under
_Commands run_.

## Rulings

| ruling                                 | result                                                                                                                                                                                                                                                                              |
| -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R1 separate workspace + root `exclude` | confirmed: root `members` is an explicit list; `Makefile` lint/typecheck/build and `scripts/app-test.sh` nextest/llvm-cov/doctests all pass `--workspace`, which ignores `default-members`. `exclude` is not needed with an explicit list but is harmless and documents the intent. |
| R2 second lock file scanned            | confirmed                                                                                                                                                                                                                                                                           |
| R3 SIGKILL                             | confirmed: the SIGTERM log-off reasoning is right. SIGHUP (openconnect's documented "disconnect without log-off", which runs vpnc-script) would also work. SIGKILL skips vpnc-script's disconnect phase, which must be a known limit (F5 e).                                        |
| R4 one `sudo -v`, kill script          | confirmed. Note: the `docker build` and the scenarios' compile run after `sudo -v`, so a cold build eats into sudo's 5-minute timestamp (Known limit 8). Re-running `sudo -v` just before step 6 would keep it fresh.                                                               |
| R5 Agent not running                   | confirmed: `packaging/bundle.sh:46` sets `CFBundleExecutable` to `agent`, and `cargo run -p agent` is also `agent`.                                                                                                                                                                 |
| R6 DTLS off                            | confirmed (no `udp-port` disables UDP in ocserv)                                                                                                                                                                                                                                    |
| R7 port retry                          | confirmed                                                                                                                                                                                                                                                                           |
| R8 one-file allow-list                 | confirmed (narrower than §2, still "by path")                                                                                                                                                                                                                                       |
| R9 exit codes                          | confirmed; the plan text contradicts it at step 1e (F5 d)                                                                                                                                                                                                                           |

## Checklist

| item                            | result                                                                                                                                          |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model / refusal shapes | FAIL: G6's allow-list is open (F3)                                                                                                              |
| 2 Kinds                         | FAIL: G4's after-hook misses `Disconnecting{}` and `Exited` (F1)                                                                                |
| 3 Locks                         | N/A: no lock; `make it` builds into `target/it` and doesn't take the heavy-run lock                                                             |
| 4 AC → test rows                | FAIL: the `suspend_and_kick` post-Kick assert depends on unverified Helper output (F4). Other rows map; the scenario rows are green-only (note) |
| 5 Known limits                  | FAIL: the Helper Tunnel left after an interrupt is not stated (F2); more limits missing (F5 e)                                                  |
| 6 Siblings                      | FAIL: the interrupt cleanup covers the container but not its sibling, the Helper's test Tunnel (F2)                                             |
| 7 Doc fixes                     | FAIL (wording): sites and exact text missing (F5)                                                                                               |
| 8 Outbound order                | N/A: no product outbound call                                                                                                                   |
| 9 Stale text                    | FAIL (wording): plan-internal contradictions (F5 d, f)                                                                                          |

Self-review rows marked pass that fail: item 2 (Kinds, see F1), item 5 (Known limits, see F2 and F5 e),
item 6 (Siblings, see F2), item 7 (Doc fixes, see F5).

## Findings (most severe first)

### F1. G4 after-hook does not classify every `TunnelState` kind (check 2)

`016-log-plan.md:61-65` (`scenario::run`): "when it names this scenario's `profile_id` and is not
`Idle`, `Disconnect`; a state for another Profile is left alone". Per `crates/core/src/ipc/tunnel.rs:84-124`,
`Disconnecting {}` carries no `profile_id`, so the rule does not say what it yields. `Exited{own id}`
"is not Idle" and names this scenario's id, so the hook sends `Disconnect` to a Tunnel that has
already ended. That happens after `wrong_password` and `pin_mismatch`, and after `cookie_rejected_then_password`
fails between its two Connects. The Helper's answer there (`Refused` or `Disconnected`) is not planned for, so the
hook can fail a passing scenario.

What fixed looks like: a closed table in the plan. Before-hook: `Idle` → run; anything else → the
scenario fails and nothing is sent. After-hook: `Idle` → done. `Exited{own}` → done (that `Status` read
consumed it). `Connecting`, `Connected` or `Suspended` with the own id → `Disconnect`, expect `Disconnected{..}`,
then `Status` is `Idle`. `Disconnecting{}` → poll `Status` for up to 30 s until `Idle` or `Exited{own}`, else
fail. Any state naming another id → no command, the scenario fails. Add a unit row
`scenario::tests::after_hook_action` covering all six kinds plus the foreign-id case.

| shape                                                   | result                                   |
| ------------------------------------------------------- | ---------------------------------------- |
| `Idle`                                                  | covered                                  |
| `Connected{own}` / `Connecting{own}` / `Suspended{own}` | covered                                  |
| `Connected{other}`                                      | covered (fail, no command)               |
| `Disconnecting{}` (no id)                               | not classified                           |
| `Exited{own}`                                           | classified as "Disconnect": wrong action |

### F2. Interrupt or kill mid-scenario leaves the test Tunnel running in the root Helper (checks 5, 6)

The EXIT trap (`016-log-plan.md:123-124, 133`) removes only the container. A Ctrl-C, a SIGTERM or a
`cargo test` crash during a scenario skips the after-hook, because the process dies. The Helper's openconnect then
keeps its utun and the `10.217.66.0/24` route while it retries the removed gateway (openconnect's
reconnect timeout). The next `make it` refuses as Busy with "disconnect it first", while R5 requires the Agent
(the only UI that can disconnect) to be quit. The plan's sibling table lists the container but not this Tunnel,
and it is not a known limit either.

What fixed looks like (preferred): `scenario::run` appends each fresh `ProfileId` to
`target/it/run-profiles` before `Connect`. `cleanup` first runs
`cargo run … --bin it-preflight -- --disconnect-own target/it/run-profiles`, which sends `Disconnect`
only when `Status` names one of those ids (the G4 rule), then removes the container. Add an
it-script row: the fake `cargo` logs `it-preflight --disconnect-own` before `docker rm` on SIGINT, on SIGTERM and
on a failing scenario. Alternative: a Known limit plus a README fix line (start the app and Disconnect, or
`sudo launchctl kickstart -k` the Helper). Both must be written down.

| shape                                             | result                              |
| ------------------------------------------------- | ----------------------------------- |
| scenario assertion fails (after-hook runs)        | covered                             |
| Ctrl-C to the process group                       | container removed, Tunnel left      |
| SIGTERM                                           | container removed, Tunnel left      |
| `cargo test` killed / OOM / panic=abort           | container removed, Tunnel left      |
| deadline exceeded inside a body (after-hook runs) | covered if the hook runs on timeout |

### F3. G6 (Dockerfile pins) allow-list is not closed (checks 1, 2)

`016-log-plan.md:156`. `COPY` is allowed with no argument rule, so `COPY --from=debian:latest / /`
pulls an image by a floating tag, which breaks AC5 "nothing is pulled by a floating tag". RUN flags are
not stated, so `RUN --mount=type=bind,from=alpine,…` also pulls an image. The package word is `name=<value>` with
`<value>` open: `ocserv=1.*`, `ocserv=` and `ocserv=${X}` with `ARG X` (no default, or overridden by
`--build-arg`) all pass. The guard also refuses quotes, but the plan's `printf … | ocpasswd` step needs
the password as an argument. The plan does not show that the real RUN line passes its own guard.

What fixed looks like: `COPY` is exactly two words, a relative source inside the context and an absolute
destination, with no flags. No `RUN` flags. Each `ARG` has a literal default. A version is a literal or `${NAME}`
of such an `ARG`, matching Debian's version charset `[0-9A-Za-z.+~:-]+` (no `*`, `?`, empty). Write the
exact ocpasswd RUN line in the plan (e.g. `. /tmp/it-user.env && printf %s\\n%s\\n $IT_PASSWORD $IT_PASSWORD | ocpasswd -c …`
with a password charset of `[A-Za-z0-9]`, so no quoting is needed). Add the shapes below to the refused-shapes row.

| shape                                                          | result                 |
| -------------------------------------------------------------- | ---------------------- |
| `COPY --from=debian:latest / /`                                | passes (should refuse) |
| `RUN --mount=type=bind,from=alpine,target=/x true`             | unspecified            |
| `RUN apt-get install -y ocserv=1.*`                            | passes (should refuse) |
| `ARG OCSERV_VERSION` (no default) + `ocserv=${OCSERV_VERSION}` | passes (should refuse) |
| `RUN apt-get install -y ocserv=`                               | unspecified            |
| `FROM debian:bookworm-slim`                                    | refused (covered)      |

### F4. `suspend_and_kick` post-Kick assert relies on unverified Helper output (check 4)

`016-log-plan.md:81`: "afterwards the stream reaches `Connected{profile_id}` within 60 s". The Helper
emits a new `Connected` event only when openconnect prints another `Configured as` line
(`crates/helper/src/tunnel/tests.rs:637-667`, T22). Whether openconnect reprints that line after a SIGUSR2 CSTP
reconnect is not established. If it does not, the wait times out and AC1 fails on correct code.

What fixed looks like: after `Kicked{}`, read events for a fixed 15 s window. Fail on any state other than
`Connected{profile_id}` (`Exited`, `Idle`, `Disconnecting`). Then `Status` is
`Connected{profile_id}` and `default_gateway()` is unchanged. Update the row at `016-log-plan.md:175`.

| shape                                | result                                             |
| ------------------------------------ | -------------------------------------------------- |
| openconnect reprints `Configured as` | passes both forms                                  |
| openconnect reconnects silently      | 60 s timeout, false fail                           |
| reconnect fails → `Exited`           | caught by both forms                               |
| reconnect slower than the window     | caught: `Exited` arrives later; final Status check |
| no reconnect at all (signal lost)    | not caught by either (note)                        |

### F5. [wording] Doc fixes and plan text: missing sites and exact text (checks 7, 9)

Add these rows to _Doc fixes_ (old → new):

a. `docs/03-backlog/tasks/p01-mvp/016-ocserv-integration-test-target-make-it.md:34-36` (§2 step 1):
`checks prerequisites: Docker running, the Helper installed and answering \`Ping\` (002), the pinned openconnect present (005); each missing one stops with the fix (\`make helper-install\`, start Docker);`   →`checks prerequisites: Docker running, the pinned openconnect present (005), the Agent not running, the Helper installed, answering \`Ping\` (002) and \`Idle\`, and \`sudo -v\` granted; each missing one stops with exit 2 and the fix (start Docker, \`make helper-install\`, quit OpenConnect UI, disconnect the Tunnel);`

b. `…016….md:140` (§11): `` `make helper-install`, start Docker, `make it` `` → `` `make helper-install`, start Docker, quit OpenConnect UI, `make it` (one sudo prompt) ``

c. `…016….md:113` (§8 Known limits): after limit 3 add the plan's limits 4-10 verbatim as 4-10, plus the new ones in (e) as 11-15.

d. `016-log-plan.md:110`: `1. Prerequisites (each failure: one stderr line naming the fix, exit 2, no \`docker run\`):`   →`1. Prerequisites (each failure: one stderr line naming the fix, exit 2, no \`docker run\`; step e is a build, its failure exits 1 per R9):`.
   `016-log-plan.md:153`(G3):`no container starts unless all seven pass`stays;`every other status → exit 2 with the fix`→`every other status → exit 2 with the fix (1e: exit 1)`.

e. `016-log-plan.md` _Known limits_, add: 11. `The kill step is SIGKILL: vpnc-script's disconnect phase does not run for that Tunnel (the kernel removes the utun and its routes).` 12. `Only ocserv and openssl are pinned by version; their Debian dependencies come from the bookworm mirror at build time.` 13. `An installed Helper older than tasks 013/014 answers Ping and Status but refuses ProbeFingerprint, Suspend and Kick; those scenarios fail: run make helper-install.` 14. `The test client is an unsigned binary checked by uid only; when the Helper adds the release code-signature peer check, make it needs a matching dev-signing path.` 15. `A SIGTERM sent to scripts/it.sh alone (not its process group) runs the cleanup only after the foreground cargo test ends.` (Or run step 6 as `cargo … & wait $!`, and drop this limit.)

f. `016-log-plan.md:130-131` (step 6): delete `(plus the pinned path as \`OCUI_IT_OPENCONNECT\`)`. At `:59`,
   `` `kill_openconnect(kill)`(runs`OCUI_IT_KILL`, `` → `` `kill_openconnect(kill)`(runs`OCUI_IT_KILL <ocui_core pinned openconnect path>`, the path from `ocui_core::openconnect`paths, not an env var; ``.
  `ItEnv` reads three variables; the fourth exported one was read by nothing.

g. `016-log-plan.md:120` (1f): `` `4` → "the Helper is running a Tunnel: disconnect it first" `` →
`` `4` → "the Helper is not Idle (state printed above): disconnect that Tunnel in OpenConnect UI, quit it, run make it again" `` (`Exited` and `Suspended` are not "running").

h. `.gitleaks.toml:1-2`: `# gitleaks with its default rules. Paths skipped (closed list): build output and the security\n# databases \`make security-db\` fetches; both are git-ignored.`   →`# gitleaks with its default rules. Paths skipped (closed list): build output and the security\n# databases \`make security-db\` fetches (both git-ignored), and the committed make it fixture tests/it/ocserv/it-user.env.`
The plan's row would leave "both are git-ignored" false.

## Non-blocking notes

- accept: R1 `exclude` is redundant with the explicit `members` list but harmless.
- defer to the implementer's first `make it` run: openconnect's gateway is 127.0.0.1, so vpnc-script's
  gateway host route add/delete targets loopback. Assert `route -n get 127.0.0.1` still names `lo0` after
  `disconnect_clean` (cheap; protects §4c "the Mac's own network must keep working").
- accept: the scenario rows give only a green assertion (integration tests of existing code). The red is a
  mutated expectation seen failing once, recorded in the round log.
- accept: `disconnect_clean` set difference: require exactly one new utun, else fail with the set.

## Commands run

| command                                                                                                                                                  | exit |
| -------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                                                                       | 0    |
| `git log --oneline -3` / `git rev-parse HEAD` / `git status --short`                                                                                     | 0    |
| `cat` task doc, plan; `sed` ADR 0003, spec sections, `general.md` _Claims and guards_                                                                    | 0    |
| `grep` root `Cargo.toml` members, `--workspace` in `Makefile`/`scripts/*.sh`, `CFBundleExecutable` in `packaging/`                                       | 0    |
| `grep`/`sed` `crates/core/src/ipc/{message,tunnel}.rs`, `crates/helper/src/{lib.rs,server/listener.rs,tunnel/}` (read-only fact checks)                  | 0    |
| `grep` doc-fix sites: `README.md:103-108`, `app.md:30-36`, `Makefile:70-73`, `scripts/app-security.sh:1-12`, `.gitleaks.toml:1-4`, task doc line numbers | 0    |
