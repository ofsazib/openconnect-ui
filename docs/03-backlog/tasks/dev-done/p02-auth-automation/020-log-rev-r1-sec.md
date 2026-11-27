# 020 — review round 1, security pass

verdict: FAIL
mode: security
pass_sha: 0a7f2a69c9466344deca089b493e4564a660b4ff

Scope: the security surface of `git diff origin/dev...task/020-…` only: the Agent-side `--authenticate` process (pin check, argv, env, kill paths), the stdout cookie rule, Session cookie storage and hand-off, the Profile schema v2, the SSO password and TOTP deletion, and the guards G1–G6. Checks h, i and k, plus the 4b probes. 4.0–4.2 and checks a–g were skipped (security mode; the normal reviewer runs them). The full gate was not run, by policy. run: quick, so no test-related and no baseline.

## Tests and probes run

- Core: `openconnect::sso` and `openconnect::pin` unit tests, 10 of 10 pass.
- Agent `sso` tests (`platform::sso` real spawn, `runtime::sso`, `tests/*` sso rows): **not run by this pass**. The permission system refused both `make x CMD="cargo nextest …"` and `cargo nextest run -p ocui-agent`. They are left to the normal reviewer. My kill, env and argv evidence comes from reading the code, not from a run.
- `make security`: exit 2. Only `gitleaks (commits)` fails, on a4466e6 `tests/it/ocserv/it-user.env`. That is KF-004: `git merge-base --is-ancestor a4466e6 HEAD` says it is not in this branch. Gitleaks over the working tree, cargo audit, cargo deny and osv-scanner are clean. `exacl` was already a workspace dependency (Helper); the only Cargo.lock change adds it to the Agent.

## Findings

### 1. The threat model is not updated for the two capabilities SSO gives the gateway and local processes (check i, check h)

- Where: `docs/01-technical-specs/05-security/threat-model.md:22-34`. The diff adds only a Boundaries clause. _Entry points_, the STRIDE table and _Accepted risks_ are unchanged. The task doc §8 Known limits and plan _Known limits_ 1–15 don't cover either item below. The file's own header says "updated by any task that adds an entry point".
- What's wrong:
  - (a) With `--external-browser=/usr/bin/open`, openconnect runs `/usr/bin/open <login URL>` as the user. The gateway's `sso-v2-login` reply chooses that URL. The threat model lists the gateway as an untrusted actor ("Malicious or compromised VPN server"). That actor can now make the user's Mac open any URL `open` accepts, with no click: `file://` paths (apps, documents), `x-apple.*:` and third-party app URL schemes, `https` to any host. `open` also parses a leading-dash token as an option (probe 12). Before this task the gateway could only send openconnect output and pushed config to the root Helper.
  - (b) openconnect 9.21 listens on 127.0.0.1:29786 for the browser's redirect. Any local process or user can connect to it while a sign-in runs. If another process holds the port first, openconnect fails ("Failed to listen on local port 29786", read from the installed binary's strings): a denial of service, not a token theft. Plan review accepted this listener as "unverified, QA to test". Its behaviour is now known and belongs in the threat model.
- How found: read the diff of threat-model.md; probes 12 and 13 below.
- Fixed looks like: threat-model.md gets _Entry points_ rows for (a) the gateway-chosen login URL handed to `/usr/bin/open` and (b) openconnect's 127.0.0.1:29786 listener during a sign-in. Each gets a STRIDE row with its control, or an _Accepted risks_ entry with an owner. Possible controls for (a): the Server fingerprint pin limits the actor to the trusted gateway; a pinned `--external-browser` wrapper could allow only `https:` URLs. The task doc §8 and plan _Known limits_ gain the same lines. Picking control vs accepted risk is a human decision; the doc update is required either way.
- Class: new attacker-reachable capabilities that a `security_sensitive` task adds without updating the threat model.

| shape | result |
| --- | --- |
| gateway login URL → `/usr/bin/open` (any scheme) | not in threat model, Known limits or plan |
| login URL starting with `-` → `open` option | `open` treats `--badflag` / `-h` as options (probe 12); whether openconnect passes such a URL through unchanged is unverified |
| local process connects to 127.0.0.1:29786 during a sign-in | not in threat model (plan review: "QA to test") |
| local process holds 29786 first | openconnect refuses to listen, so the sign-in fails (DoS); not documented |
| `Spawning external browser '%s'` (URL) on openconnect stderr | stderr is null: not logged (holds) |
| Boundaries line names the `--authenticate` child | present (holds) |

## Probe table

| # | probe | result |
| --- | --- | --- |
| 1 | cookie line siblings: TAB, DEL, `"`, NUL, `\r` inside, CRLF, lower-case `cookie=`, `COOKIE =`, trailing space, `''` either end, UTF-8 `é`, ANSI escape prefix | all refused, no cookie (temp probe, core) |
| 2 | 1 MiB line in 777-byte chunks, then a valid cookie | the cookie after it is taken; the cut line is dropped |
| 3 | `COOKIE='evil'\n` as the tail of a cut 4096+ byte line | refused (no cookie from a cut line's tail) |
| 4 | `* ? ! { } ~ # % ^ = [ ]` inside the quotes | accepted. The D6 list is closed and plan review accepted it. The cookie goes only to stdin and the Keychain, never to a shell (note) |
| 5 | `check_pinned_path` on the real filesystem: good file, wrong owner, ACL true, 0775, parent 1777, symlink file, symlinked parent, missing, relative bare name | Ok / NotRootOwned / Acl / Writable / ParentWritable / Symlink / ParentNotDirectory / Missing / Err, as the rule says |
| 6 | `…/symlinked-dir/sub/../openconnect` | Ok: the parent is taken lexically. Not reachable: production uses the constant absolute `paths::OPENCONNECT` (note) |
| 7 | schema: v2 `sso` with each of gp, pulse, nc, f5, fortinet, array | refused |
| 8 | schema: v1 with `auth`; `auth` = `"Sso"`, `" sso"`, array, inline table, duplicate key, `true`; version `2.0`, `-1`, `0`, `3`, `"2"`, `1e0` | all refused; v1 without `auth` → Password |
| 9 | `test-builders` (`with_auth_unchecked`) in the non-test graph | `cargo tree -e normal,features` for agent: only `default`; `-e normal,dev,features`: `test-builders` appears. The method is `cfg(any(test, feature = "test-builders"))` |
| 10 | Agent spawn sites | `tokio::process::Command::new` only in `platform/sso.rs:82`, after `check_pinned_path` in the same function; app.md's "The Agent runs one" holds |
| 11 | new log lines in the diff | id, kind, count and reason labels only. No URL, output line or cookie. `connect_failed` logs `e.kind()` |
| 12 | `/usr/bin/open -h`, `/usr/bin/open --badflag` | parsed as options (usage / "unrecognized option") |
| 13 | strings of openconnect 9.21 (Homebrew) | "Failed to listen on local port 29786", "Accepted incoming external-browser connection on port 29786", "Spawning external browser '%s'" |
| 14 | killpg after child exit (pid reuse) | the `Control` keeps the tokio `Child` (unreaped zombie) alive while any Arc holds it, so the pgid can't be reused under `killpg` (read) |
| 15 | cookie bytes in memory | read buffer zeroized after each feed; `LineReader` zeroizes its line; the frame is `Zeroizing<Vec<u8>>` (read) |

## Notes (non-blocking)

- accept: D6's closed SHELL_BYTES list leaves glob and history characters (`* ? ! { } ~ #`) allowed. That is harmless because the cookie never reaches a shell, and plan review ruled on it.
- accept: `check_pinned_path` takes the parent lexically (probe 6). The production path is a constant with no `..`.
- accept: the Agent `sso` tests were not run in this pass (permission refused). The normal review's 4.1 covers them.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git diff --stat origin/dev...HEAD` / `git diff origin/dev...HEAD -- …` | 0 |
| `cargo nextest run -p ocui-core -E 'test(/openconnect::sso/) \| test(/openconnect::pin/)'` | 0 |
| `make x CMD="cargo nextest run -p ocui-agent -p ocui-core -E …"` | refused by permission system |
| `cargo nextest run -p ocui-agent -E 'test(/sso/)'` | refused by permission system |
| `cargo nextest run -p ocui-core --test zz_probe_020_sec --no-capture` (temp probe, deleted) | 0 |
| `cargo tree -p agent -e normal,features` / `-e normal,dev,features` | 0 |
| `make security` | 2 (gitleaks commits only, KF-004) |
| `git merge-base --is-ancestor a4466e6 HEAD` | 1 (not an ancestor) |
| `node scripts/claims-scan.mjs` | 0 (115 lines) |
| `/usr/bin/open -h`, `/usr/bin/open --badflag` | 1 |
| `strings /opt/homebrew/opt/openconnect/lib/libopenconnect*.dylib \| grep …` | 0 |
