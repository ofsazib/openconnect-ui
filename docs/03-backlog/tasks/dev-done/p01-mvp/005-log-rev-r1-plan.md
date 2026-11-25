# 005 — review, round 1, plan

verdict: FAIL
mode: plan
pass_sha: af40804f8e9500e1bf363db20ea5e0ecd8bf6059

Read: task doc, `005-log-plan.md`, `general.md` _Claims and guards_ / _Guards_, app.md _Privileged
helper and IPC_, register NFR-SEC-003 and gap 7, 006 task doc (consumer of `verify()` / `build`),
001 plan (validated types). No source, tests, `make` or code probes (plan mode). Host facts were
read from the installed Homebrew openconnect (`otool -L`, `--version`, vpnc-script `HOOKS_DIR`).

## Checklist

| item                           | result                                                                                                   |
| ------------------------------ | -------------------------------------------------------------------------------------------------------- |
| 1 Threat model, refusal shapes | G1, G2 pass. G3 fails: allow-list open (F1)                                                              |
| 2 Kinds                        | FAIL: `command -v` hit kinds not a closed list (F1); self-review said pass                               |
| 3 Locks                        | N/A — no lock, no shared row                                                                             |
| 4 AC → test rows               | FAIL: flood probe claims T14, T14 has no row (F2); T6(b) asserts the wrong reason (F3)                   |
| 5 Known limits                 | wording: KL1/KL3/§4c untrue for Homebrew's versioned libopenconnect (F4)                                 |
| 6 Siblings                     | pass (PATH-resolved tools = KL7, follow-up; see notes)                                                   |
| 7 Doc fixes                    | wording: §2 signature row missing (F5); §8 rows and AC8 lack exact text (F6, F7); §8 localized line (F8) |
| 8 Outbound order               | pass — all metadata checks before the one `--version` run; install checks before any write               |
| 9 Stale text                   | pass                                                                                                     |

## Findings (most severe first)

### F1 — G3 install source allow-list is open: any `PATH` hit passes (blocking)

Plan _Install_ step 1–2 and G3: any `command -v openconnect` hit with a valid charset is accepted
and its prefix taken as `dirname(dirname(hit))`. Task §2 names `(Homebrew, /opt/homebrew or
/usr/local)`; register gap 7 says "the pinned-path rule needs the allowed list". Under `sudo` the
caller's `PATH` decides, so a user-writable directory before Homebrew's `bin` (`~/bin`,
`~/.local/bin`) with a planted `openconnect` + `../etc/vpnc/vpnc-script` gets both copied to the
root-owned pinned paths — the exact swap the task exists to close. `general.md` _Guards_ rule 5:
the allow-list lists what passes.
Fixed looks like: the hit must equal `$PREFIX/opt/homebrew/bin/openconnect` or
`$PREFIX/usr/local/bin/openconnect` (`$PREFIX` empty in production, the test prefix in tests);
its `realpath` must start with `<brew>/Cellar/openconnect/`; `script_src` = `<brew>/etc/vpnc/vpnc-script`
with `realpath` under `<brew>/`; anything else → exit 2 `openconnect at <hit> is not a Homebrew
install (/opt/homebrew or /usr/local)`. T20 gains the sibling rows below; G3's allow-list and
the task §2 / AC8 text follow (F6, F7). Class: open allow-list on an install-time source.

| shape (not in the plan's kinds)                                         | plan result                                |
| ----------------------------------------------------------------------- | ------------------------------------------ |
| `~/bin/openconnect` (+ `~/etc/vpnc/vpnc-script`) earlier on `PATH`      | installed as root                          |
| `/opt/local/bin/openconnect` (MacPorts)                                 | installed if `etc/vpnc/vpnc-script` exists |
| `/tmp/x/bin/openconnect` + `/tmp/x/etc/vpnc/vpnc-script`                | installed                                  |
| `/opt/homebrew/bin/openconnect` → symlink outside `Cellar/openconnect/` | installed                                  |
| `/usr/local/bin/openconnect` on Apple Silicon (Rosetta brew)            | installed (fine; stays allowed)            |

### F2 — Flood probe has no test row; its outcome is unstated (blocking)

Matrix row "`--version` floods output → at most 4096 bytes read; first line rule | T8, T14". T8 is
the pure parser; T14 has no flood row. With the reader stopping at 4096 bytes and dropping the
pipe, the child gets SIGPIPE or blocks: the result is `VersionExit` or `VersionTimeout`, not the
first-line rule, and the plan doesn't say which. Fixed: T14 rows (a) `OpenConnect version v9.21`
then 1 MiB of `x` → the stated outcome (e.g. `Ok` if the reader drains and discards past 4096, else
`VersionExit`); (b) 8 KiB with no `\n` → `VersionUnsupported` (or the stated outcome). Same for the
install (T20). Class: matrix probe pointing at a row that doesn't hold it.

| shape                                  | covered?      |
| -------------------------------------- | ------------- |
| v9.21 line + 1 MiB tail                | no            |
| 8 KiB with no newline                  | no            |
| 4095 / 4096 / 4097-byte first line     | no            |
| flood on stderr only (stderr → null)   | yes by design |
| install `head -c 4096` with 1 MiB tail | no            |

### F3 — [wording] T6(b) asserts the wrong `ServerUrl` reason

001's grammar checks whitespace (step 2) before the leading dash, so `-s /tmp/x` is `Whitespace`.
`005-log-plan.md` T6, old: ``(b) `ServerUrl::try_from("-s /tmp/x")` → `Err` (LeadingDash).``
→ new: ``(b) `ServerUrl::try_from("-s /tmp/x")` → `Err(Whitespace)`; `ServerUrl::try_from("-s")` → `Err(LeadingDash)`.``

### F4 — [wording] KL1, KL3 and §4c misstate what `brew upgrade` does to the pinned copy

Host: the Homebrew binary links `/opt/homebrew/Cellar/openconnect/9.21/lib/libopenconnect.5.dylib`
(versioned keg, user-writable). After `brew upgrade openconnect` (default cleanup removes the old
keg) or `brew uninstall openconnect`, the pinned copy can't load: `verify()` refuses with
`VersionExit` (dyld abort) until `make helper-install` is re-run. The code is right; the text isn't.

- Task §8 KL1, old: `The pinned binary still loads Homebrew's dylibs (GnuTLS etc.) from user-writable paths;` → new: ``The pinned binary still loads Homebrew's dylibs (libopenconnect from its versioned `Cellar/openconnect/<v>/lib`, GnuTLS etc.) from user-writable paths;``
- Task §8 KL3, old: ``After `brew upgrade openconnect`, the Helper keeps running the old copy until `make helper-install` is re-run.`` → new: ``After `brew upgrade openconnect`, the pinned copy is unchanged; once Homebrew removes the old keg (its default cleanup) or after `brew uninstall openconnect`, the copy can't load its libopenconnect and `verify()` refuses (`VersionExit`) until `make helper-install` is re-run.``
- Task §4c OS states, old: `` `brew upgrade openconnect` doesn't change the pinned copy (re-run `make helper-install`);`` → new: `` `brew upgrade openconnect` doesn't change the pinned copy, but once the old keg is removed the copy fails `verify()` (`VersionExit`) until `make helper-install` is re-run (Known limit 3);``
- Plan _Known limits_ 1 and 3: same text as the task §8 rows above.

### F5 — [wording] `&ProfileFields` deviation has no Doc fixes row

Ruling: accept — `ProfileFields` is 001's one validated type (`ProfileFields::parse`), the id isn't
an argv input, and 006's `ProfileWire` decodes to it; a `Profile` caller passes `profile.fields()`.
Self-review item 7 marked pass; this site was missed.
Task §2 first bullet, old: `build(profile, auth: AuthInput) -> Vec<OsString>` → new:
`build(profile: &ProfileFields, auth: AuthInput) -> Vec<OsString>` (001's validated fields; a
`Profile` passes `profile.fields()`).

### F6 — [wording] §2 install bullet and §8 known limits need exact text (with F1)

- Task §2 install bullet, old: ``resolve `command -v openconnect` (Homebrew, `/opt/homebrew` or `/usr/local`) to its real file, copy it and `etc/vpnc/vpnc-script` to the pinned paths`` → new: ``resolve `command -v openconnect`, which must be `/opt/homebrew/bin/openconnect` or `/usr/local/bin/openconnect` (Homebrew), to its real file under `<prefix>/Cellar/openconnect/`, copy it and `<prefix>/etc/vpnc/vpnc-script` (prefix = `/opt/homebrew` or `/usr/local`, the one the hit is in), staged in a private temp dir and version-checked there, to the pinned paths``
- Task §8 Known limits, append:
  ``4. Install finds openconnect through the `PATH` that `sudo` passes; a sudoers `secure_path` without the Homebrew `bin` makes install refuse (exit 2, "not found on PATH").``
  ``5. `verify()` checks each pinned file and its parent directory only, not `/Library` or `/` above it (both root-owned on a stock macOS).``
  ``6. `helper-install.sh` runs `cp`, `chmod`, `mv`, `plutil`, `launchctl` and the other tools it calls through the caller's `PATH` while root (002 behaviour); a user-writable `PATH` entry before `/bin` could shadow them. Follow-up Bug.``
  (renumber the plan's KL list to match, or keep the plan's numbers and use 4, 5, 7 in §8 — one numbering in both.)

### F7 — [wording] AC8 refusal list must be the closed list the script checks

Task AC8, old: `refuses (exit 2) when openconnect is missing or not v9.x` → new: ``refuses (exit 2), changing nothing, when openconnect is not found on `PATH`, is not `/opt/homebrew/bin/openconnect` or `/usr/local/bin/openconnect`, its real file is not a regular executable under `<prefix>/Cellar/openconnect/`, its `--version` fails, takes over 5 s or isn't v9.x, or `<prefix>/etc/vpnc/vpnc-script` is missing or not a regular file``

### F8 — [wording] §8 localized-prefix line contradicts the plan's rule

The plan refuses a localized prefix (and prevents one: `env_clear()`, no `LANG`/`LC_*`).
Task §8, old: ``- `--version` prints extra lines or a localized prefix → only the first line is parsed.`` → new: ``- `--version` prints extra lines → only the first line is parsed; it runs with a cleared environment (C locale), and a first line that isn't `OpenConnect version v9.N` (localized or otherwise) is refused.``

## Notes (non-blocking)

- KL7 (`PATH`-resolved tools under root, 002): accept for this task, defer to a follow-up Bug
  (proposed: "helper-install.sh: pin tool paths under sudo"). Reason: pre-existing; a fix changes
  002's stub-`launchctl`-on-`PATH` test harness; a process that can write the caller's `PATH` dirs
  can already wrap `sudo` in the shell rc. Cheap here: the new calls tests don't stub
  (`mktemp`, `env`, `head`) can use `/usr/bin/…` paths like `/bin/realpath`. Flag: guard.
- Accept: vpnc-script hooks dir is `HOOKS_DIR=/etc/vpnc` (root-owned), not a Homebrew path; the
  script prepends to `PATH` from its env — 006 must keep `env_clear()` + fixed `PATH` (it does).
- Accept: T17 `compile_fail` passes on any compile error; keep the field names exact in the doctest.

## Commands run

| command                                                                                                    | exit |
| ---------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                         | 0    |
| `git log --oneline -3` / `git rev-parse HEAD` / `git status --short` / `git diff --stat origin/dev...HEAD` | 0    |
| `otool -L`, `openconnect --version`, `grep HOOKS_DIR` on the host Homebrew install (read-only)             | 0    |
