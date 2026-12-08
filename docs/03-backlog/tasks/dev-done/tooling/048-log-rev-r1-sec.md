# 048 — review round 1, security pass

verdict: FAIL
mode: security
pass_sha: f2e93dd0f1ec43a8f58aafab20499d6a422430fc

Scope: security surface only (reviewer-rare _Security pass_): steps 1–2, step 4b probes, checks
h, i, k on the root script (install.sh), the cask's root actions and guards G1/G2. 4.0–4.2 and
checks a–g are the normal review's. Full gate not run, by policy; run level quick: no
test-related, no preflight.

## Findings

### F1 — G1 `cask-sudo-check` allow-list too wide: a root action passes in `zap` and via `depends_on` (security guard bypass)

- Where: `scripts/release/cask-sudo-check.mjs:143-148` (zap `script`: any `executable` string, any
  `args`) and `:98-106` (only `artifacts` is checked; `depends_on`, top level and per variation, is
  never read). Claims broken by it: `cask-sudo-check.mjs:21` "(so no sudo)", plan G1 invariant
  "zap runs only a non-sudo `script`", `threat-model.md:96` "hold the rendered cask's root actions
  to a closed list", `docs/release.md:89` "zap's script without sudo".
- What: the guard pins uninstall and postflight but lets zap run any program with any arguments.
  `zap script: { executable: "/usr/bin/sudo", args: [...] }` or the template's own
  `/bin/sh -c "<string>"` with `sudo -n …` in the string is a root action; in `brew uninstall
--zap` it runs right after uninstall's `sudo: true` uninstall.sh in the same terminal, so the
  sudo ticket is cached and nothing prompts. Separately, `depends_on cask: "x"` makes
  `brew install` install another cask whose `pkg`/`installer`/sudo steps run as root — §8b "the
  cask must not become a way to run anything but the bundle's own install.sh as root".
- Reproduced: fixture `cask-info-sonoma.json` / `-sonoma-sequoia.json` with one edit, run through
  the checker: every row below exits 0 `cask-sudo-check: ok`.
- Fixed looks like: zap script pinned to the template's exact value (executable `/bin/sh`, args
  equal to the rendered `-c` string with `<id>`), as uninstall is; `depends_on` held to a closed
  key list ({`macos`, `arch`}, no `cask`/`formula`) in `casks[0]` and every variation; a T16 row per
  shape; claims above reworded to what is then checked.
- Class: closed allow-list entry too wide (value of a directive that can itself escalate) and an
  unchecked place in the structure (fail-open default over non-artifact keys).

| shape                                                                                | result                                                   |
| ------------------------------------------------------------------------------------ | -------------------------------------------------------- |
| zap script `/usr/bin/sudo -n /bin/rm -rf /Library/X`                                 | exit 0, ok (bypass)                                      |
| zap script `/bin/sh -c "sudo -n /bin/rm -rf /Library/X"`                             | exit 0, ok (bypass)                                      |
| zap script `/usr/bin/env sudo -n /bin/launchctl bootout …`                           | exit 0, ok (bypass)                                      |
| zap script `/usr/bin/osascript -e 'do shell script … with administrator privileges'` | exit 0, ok (bypass)                                      |
| zap script relative `OpenConnect UI.app/…/install.sh` (staged path)                  | exit 0, ok (bypass)                                      |
| `depends_on.cask: ["evil-pkg-cask"]`                                                 | exit 0, ok (bypass)                                      |
| `variations.sonoma.depends_on.cask: ["evil"]`                                        | exit 0, ok (bypass)                                      |
| `depends_on.formula: [...]`                                                          | exit 0 (not root by itself; refuse with the closed list) |
| zap `script.sudo: true`                                                              | exit 1 (refused, existing row)                           |
| zap trash `~/a/../../etc`                                                            | exit 1 (refused)                                         |

needs permanent test — probe (Node, from repo root):

```js
import { readFileSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
const d = JSON.parse(
  readFileSync("scripts/tests/fixtures/cask-info-sonoma.json", "utf8"),
);
const edits = [
  (c) =>
    (c.artifacts.find((a) => a.zap).zap[0].script = {
      executable: "/usr/bin/sudo",
      args: ["-n", "/bin/rm", "-rf", "/Library/X"],
    }),
  (c) =>
    (c.artifacts.find((a) => a.zap).zap[0].script.args = [
      "-c",
      "sudo -n /bin/rm -rf /Library/X",
    ]),
  (c) => (c.depends_on.cask = ["evil-pkg-cask"]),
];
for (const edit of edits) {
  const x = structuredClone(d);
  edit(x.casks[0]);
  writeFileSync("/tmp/p.json", JSON.stringify(x));
  const r = spawnSync(
    "node",
    [
      "scripts/release/cask-sudo-check.mjs",
      "/tmp/p.json",
      "--bundle-id",
      "dev.ofsazib.openconnect-ui",
    ],
    { encoding: "utf8" },
  );
  console.log(r.status, r.stdout.trim()); // today: 0 ok; fixed: 1 + named refusal
}
```

## Probes (4b)

| #   | probe                                                                                                                                                                                                                                                                                   | result                                                                                           |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| P1  | install.sh as a program, env `BASH_ENV`, `ENV`, `SHELLOPTS=xtrace:verbose`, `BASH_FUNC_cd%%`, `BASH_FUNC_exec%%`, planted `plutil`/`env`/`bash` first on PATH, `SUDO_UID=501`                                                                                                           | rc 0; nothing planted ran; helper-install.sh env = PATH, PWD, SHLVL, _ only; `--allowed-uid 501` |
| P1c | control: same `BASH_ENV` via `/bin/bash install.sh`                                                                                                                                                                                                                                     | BASH_ENV ran (stated limit; probe is sensitive)                                                  |
| P2  | `PS4=$(…)`, `SHELLOPTS=xtrace`, `BASHOPTS=extdebug`                                                                                                                                                                                                                                     | nothing ran; env 4 vars                                                                          |
| P3  | `IFS=/`, `CDPATH`, `GLOBIGNORE='*'`                                                                                                                                                                                                                                                     | rc 0, argv correct                                                                               |
| P4  | `SUDO_UID='501 --allowed-uid 0'`                                                                                                                                                                                                                                                        | one argv element; real helper-install.sh exit 2 `invalid --allowed-uid`                          |
| P5  | one arg 501 with `SUDO_UID=777`                                                                                                                                                                                                                                                         | `--allowed-uid 501` (arg wins)                                                                   |
| P6  | `DYLD_INSERT_LIBRARIES`, `LD_PRELOAD`, `HOME`, `TMPDIR`, `LC_ALL`, `TZ`                                                                                                                                                                                                                 | none reaches helper-install.sh                                                                   |
| P7  | real chain, `SUDO_UID` ∈ {0, 00, -1, +501, 0501, `501 0`, `501\n502`, 4294967295, 99999999999, abc, ` `, `$(id)`, 1e3, 0x1F5}                                                                                                                                                           | each exit 2, refused before any write                                                            |
| P8  | `SUDO_UID` unset / empty; two args; one empty arg                                                                                                                                                                                                                                       | exit 2 each                                                                                      |
| P9  | install.sh copied out of the bundle; symlink to it from outside                                                                                                                                                                                                                         | exit 2 `not inside an app`                                                                       |
| P10 | install.sh run by relative path from its directory                                                                                                                                                                                                                                      | rc 0, `--app-path` absolute                                                                      |
| P11 | Homebrew 7.0.19 source: sudo step = `/usr/bin/sudo [-A] -E -- <exe>`; `stdout_path` written only on success; guards re-evaluated in the parent for the privileged step; per-operation `{{temp}}`                                                                                        | matches plan C2/C3/K4                                                                            |
| P12 | sudo 1.9.17p2 man: `SUDO_UID` set by sudo to the invoking user's uid (overrides the caller's)                                                                                                                                                                                           | consistent with G2; not run live (no passwordless sudo here)                                     |
| P13 | cask-sudo-check JSON siblings: postflight key order shuffled → ok (same value); install step `sudo: "if_needed"`, echo `sudo_as_root` → exit 1; `__proto__` artifact → exit 1; app target `/tmp/x/…`, `//OpenConnect UI.app` → ok (appdir is the user's choice; uninstall pinned to it) | as expected                                                                                      |
| P14 | zap / depends_on siblings                                                                                                                                                                                                                                                               | F1                                                                                               |
| P15 | `container: {type: pkg}`, `caveats` text                                                                                                                                                                                                                                                | exit 0; not root actions                                                                         |
| P16 | gitleaks over the working tree (`app-security.sh worktree`) and `origin/dev..HEAD` (20 commits)                                                                                                                                                                                         | no leaks                                                                                         |

## Check h — security

- `make security` could not run: `.security-db/advisory-db` missing (needs `make security-db`,
  network). Ran gitleaks alone (P16, clean). The diff touches no Cargo.toml / Cargo.lock and adds
  no dependency, so cargo audit/deny/osv add nothing for this diff; semgrep not run.
- install.sh (G2): holds — P1–P10. Secrets: none pass through the new path (password typed into sudo only).

## Check i — claims (security surface)

- `cask-sudo-check.mjs:21`, `threat-model.md:96`, `docs/release.md:89`: broken by F1 (in F1's fix).
- `app-helper-install.sh` header (`-p`, `env -i`, SUDO_UID branch never reached, exit 2 cases): hold (P1–P9).

## Notes (non-blocking)

- accept: install.sh is user-owned inside the app and run as root by the cask (a same-user process could swap it before the sudo step). Same trust as the Agent's existing admin-prompt path (task 029); §8b "not covered".
- accept: `HOMEBREW_SUDO_THROUGH_SUDO_USER` gives the Helper the inner sudo caller's uid (K3, source-read).

## Commands run

| command                                                                                                                                                                              | exit                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------- |
| `git fetch origin`; `git diff origin/dev...HEAD` (stat, code, docs)                                                                                                                  | 0                       |
| Homebrew source reads (`system_command.rb`, `install_steps.rb`, `cask_artifact.rb`, `cask/artifact/install_steps.rb`, `abstract_uninstall.rb`, `utils/sudo.sh`, `cask/installer.rb`) | 0                       |
| install.sh probes P1–P10 on fake bundles in a temp dir (stub and real helper-install.sh)                                                                                             | 0                       |
| `node probe.mjs` / `node probe2.mjs` (cask-sudo-check siblings, P13–P15, F1)                                                                                                         | 0                       |
| `make security`                                                                                                                                                                      | 2 (advisory DB missing) |
| `bash scripts/app-security.sh worktree`                                                                                                                                              | 0                       |
| `gitleaks git --log-opts=origin/dev..HEAD`                                                                                                                                           | 0                       |
