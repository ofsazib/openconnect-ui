verdict: FAIL
mode: plan
pass_sha: 8b3c107 (plan commit c380704; 8b3c107 touches only 031-log-orch.md and 031-log-usage.md)

# 031 — plan review, round 1 (rescoped plan: root-owned copy + SHA-256 manifest)

Reviewed: `031-log-plan.md` (c380704) against the task doc on the branch, spec §Non-functional
(Security, Packaging A2), register rows NFR-SEC-003 / NFR-PLAT-002, ADR 0013, `general.md` →
_Claims and guards_, `app.md` sites named by the Doc fixes. Discarded-design files ignored as
instructed. Plan mode: no code, tests, probes or make targets; 4.0/4.2 N/A — plan mode.
Branch is 0 commits behind origin/dev.

## Checklist

| item                              | result                                                                                        |
| --------------------------------- | --------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | pass — G1–G8 each have invariant, threat line, allow-list, refusing default and exact refusal |
| 2 Kinds                           | FAIL — F3, F4 (self-review said pass)                                                         |
| 3 Locks                           | N/A — no lock; install/check overlap is KL4                                                   |
| 4 AC → test rows                  | FAIL — F5                                                                                     |
| 5 Known limits                    | FAIL — F1                                                                                     |
| 6 Siblings                        | FAIL — F2 (self-review said pass)                                                             |
| 7 Doc fixes                       | FAIL — F6–F9 (wording; self-review said pass)                                                 |
| 8 Outbound order                  | N/A — no network call or job                                                                  |
| 9 Stale text                      | F5 ("if time allows")                                                                         |

## Findings (most severe first)

### F1 — Known limits missing: install-source trust and locale catalogs (security claim, §1 objective)

- Plan G3 threat line: "not: the bundle's own bytes (the installing admin chose that app)". Not in
  the KL list, not carried to the task doc or 029. With ADR 0013, the app in `/Applications` is
  usually owned by the user. A process running as the user can edit
  `Contents/Helpers/openconnect/lib/*.dylib`. At the next admin-approved (re)install (029 asks on
  every update), root copies those bytes and hashes them into the manifest. Same for
  `target/release/openconnect-bundle` under `make helper-install`. This is a user-to-root path the
  §1 sentence "Nothing the user can write runs as root." denies.
- P6 found `<brew>/share/locale` in openconnect and gnutls. No KL says why it is safe
  (`env_clear` leaves no `LANG`/`LC_*`, so the C locale reads no catalog).
- Class: user-writable input reaching the root openconnect outside the manifest.
- Fixed = plan KL entries + Doc fixes rows for task doc §8 (numbered as F6), §1 (F8), 029 §8 and
  `threat-model.md`:
  - "14. The install step trusts its source tree: it copies the bytes `<app>/Contents/Helpers/openconnect` (or `target/release/openconnect-bundle`) holds at that moment. A process running as the user that can write the app bundle and changes those files before an administrator-approved (re)install gets its code run as root; with ad-hoc signing (ADR 0013) there is no signature to check the source against."
  - "15. openconnect and gnutls name `<brew>/share/locale` (user-writable) for message catalogs; the Helper's `env_clear` leaves no `LANG` or `LC_*`, so the C locale reads none. Not proven by an automated test."

| shape                                                                       | in plan as KL?      |
| --------------------------------------------------------------------------- | ------------------- |
| user edits app bundle dylib before 029 update reinstall                     | no (G3 "not:" only) |
| user edits `target/release/openconnect-bundle` before `make helper-install` | no                  |
| `<brew>/share/locale` catalogs                                              | no                  |
| p11-kit modules (`<brew>/etc/pkcs11`)                                       | yes, KL5            |
| gnutls CA file / priority file                                              | yes, KL6–7          |

### F2 — G5 sibling missing: exec-family imports (runtime code outside the manifest)

- D9/G5 cover loader symbols only. A bundled file that execs a program runs it as root just the
  same: `_execve`, `_execv`, `_execvp`, `_execl*`, `_posix_spawn`, `_posix_spawnp`, `_system`,
  `_popen`, `_fork`+exec. The same holds for p11-kit's `remote` module option, which execs a
  command from user-writable config. The _Siblings_ table does not list this class.
- Fixed = either (a) D9's closed list gains the exec family. The allow-list is then built from an
  `nm -u` probe like P7 (expected: the openconnect binary, for its `--script` wrapper; p11-kit
  if it imports them). Each allow-listed exec gets a line saying where its target path comes from
  (pinned argv / KL5 config). T66 gains a `_posix_spawn` and a `_system` importer row. Or (b) a
  KL entry naming each bundled file that imports them and where the target comes from. Add a
  _Siblings_ row either way.

| shape                                                | covered?                       |
| ---------------------------------------------------- | ------------------------------ |
| `_dlopen` from non-p11-kit lib                       | yes (G5)                       |
| `_dlopen_from` / other newer libdyld loader entry    | no (KL5 "outside list passes") |
| `_posix_spawn` / `_execve` in a bundled dylib        | no                             |
| `_system` / `_popen`                                 | no                             |
| p11-kit `remote` exec via `<brew>/etc/pkcs11` config | no (KL5 names dlopen only)     |

### F3 — D3 path and name kinds incomplete (item 2)

- D3's "system" kind is `/usr/lib/…` or `/System/…`, a prefix match. Nothing refuses `.`/`..`
  components or `//`, so `/usr/lib/../../Users/x/evil.dylib` classifies as system. Neither D3 nor
  the G4 re-check in check-release refuses it.
- D3 bundles a dependency under its basename without checking it against D7's `LibName` grammar
  (`.dylib` suffix, ≤ 128 bytes, charset) or the ≤ 253 lib count. A framework binary, a `.so` or a
  long name bundles fine and only fails later, at install or check time, on the user's Mac.
- Fixed = D3 + G4: system kind = absolute path with no `.`, `..` or empty component, under
  `/usr/lib/` or `/System/`. Anything else → exit 1. Every bundled basename must pass `LibName`
  and the count must be ≤ 253, else exit 1 naming it. T61 gains `/usr/lib/../../tmp/x.dylib` and
  `/usr/lib//x` rows; T67 gains a `Foo.framework/Foo` dep, a `libx.so` and a 129-byte name.

| shape                                   | plan result                        |
| --------------------------------------- | ---------------------------------- |
| `/usr/lib/libSystem.B.dylib`            | kept (ok)                          |
| `/usr/lib/../../tmp/x.dylib`            | kept (gap)                         |
| `/System//../Users/x.dylib`             | kept (gap)                         |
| brew dep `Foo.framework/Versions/A/Foo` | bundled, install fails later (gap) |
| brew dep `libx.so` / 129-byte name      | bundled, install fails later (gap) |

### F4 — D4 install swap: state kinds not listed (item 2)

- D4 removes only a leftover `openconnect.new`. Two cases are not covered. First install: there is
  no `openconnect` to rename to `.old`. A leftover `openconnect.old` from a crash between the two
  renames: renaming onto a non-empty directory fails, so every later install fails until a manual
  rm. T53 (uninstall) already knows `.old`; install doesn't.
- Fixed = D4 lists the states and the outcome of each:
  - no prior copy → stage renamed in;
  - prior copy → swap;
  - leftover `.new` → removed first;
  - leftover `.old` → removed first;
  - `<id>/` missing → created 0755 root:wheel with its ACL cleared;
  - `openconnect` not a directory → exit 1.
- T43 gets a row for each.

| state                                      | plan                            |
| ------------------------------------------ | ------------------------------- |
| first install (no `openconnect`)           | unstated                        |
| leftover `.new`                            | handled                         |
| leftover `.old`                            | unstated (install would fail)   |
| `<id>/` missing / inherited ACL on it      | ACL clear stated for files only |
| crash after rename 1 (only `.old` present) | unstated                        |

### F5 — AC5/AC2 test rows don't test what the AC names (item 4, item 9)

- AC5 says "The copied openconnect runs". T70 and T71 run the bundle output tree, not the
  install copy D4 writes (new files, bytes re-read; P4 checked one Mach-O, not dylibs loaded via
  `@loader_path` from the new location).
- Fixed: T71 runs `install_copy` (test owner) into a temp root, then
  `<root>/…/openconnect/bin/openconnect --version` under the sandbox; T70 does the same with the
  fixture.
- T83 (AC2, `make release-adhoc`) says "run once at the end if time allows, else _Not run_". AC2
  names that command, so _Not run_ would fail the code review.
- [wording] plan:106 "run once at the end if time allows, else _Not run_" → "run once at the end
  (required: AC2 names `make release-adhoc`); output in the impl log".

### F6 — [wording] Doc fixes rows 6–7: Known-limit numbering collides

- Plan KL4–12 ≠ task KL numbers (task KL4 = LGPL, plan KL12). "add 1b, 4–11 verbatim" plus row 7's
  "Known limit 5" gives wrong cross-references.
- Replacement for row 6 (task doc §8, append after item 4 at :122):
  - "5. Homebrew bottles carry the build host's `minos` (26.0 on the build Mac); a release built there cannot run openconnect below that macOS; `check-release.sh` warns (H1)."
  - "6. A reinstall renames the old copy away and the new one in (two renames); a check in that window refuses with `CopyInvalid`."
  - "7. Runtime loads outside the manifest: `libp11-kit` may `dlopen` modules named in `<brew>/etc/pkcs11/…` (user-writable); gnutls reaches p11-kit only for `pkcs11:` certificate URLs, which `args::build` never emits — checked by the Section 11 QA step, not by an automated test. The copy step's loader-symbol list is closed; a loader API outside it passes."
  - "8. gnutls reads its CA file from `<brew>/etc/gnutls/cert.pem` (user-writable; missing without Homebrew gnutls): data, not code; follow-up task (H5)."
  - "9. gnutls reads `<brew>/etc/gnutls/config` (user-writable priority settings): data, not code; follow-up task (H5)."
  - "10. The Agent's SSO run uses the root-owned copy with 020's file check, no hash check (it runs as the user)."
  - "11. An Agent and a Helper from different builds fail to decode `CopyInvalid` / `CopyCheckTimeout` (no protocol bump); 029 reinstalls on update."
  - "12. 029 must call `helper --install-openconnect` and remove `<id>/openconnect` on unregister."
  - "13. A stuck check worker (stalled filesystem) keeps its thread until its read returns; at most 4 are outstanding."
  - Items 14 and 15 come from F1.
- Row 7: "(Known limit 5)" → "(Known limit 7)".

### F7 — [wording] Doc fix row 8 breaks the sentence; frontmatter missed

- Row 8 → replace the whole §2 bullet (:57-58) "A new ADR (next free number) on shipping dynamically linked LGPL openconnect and its libraries with notices and a source offer." → "ADR 0014: shipping dynamically linked LGPL openconnect and its libraries with notices and a source offer; ADR 0015: `disable-library-validation` on the bundled openconnect binary only."
- New row: task doc :11 `adr_refs: [0001, 0013]` → `adr_refs: [0001, 0013, 0014, 0015]`.

### F8 — [wording] Doc fix sites missing

- Task doc :31 "Nothing the user can write runs as root." → "Once installed, the root Helper runs openconnect only from files of the root-owned copy that match its manifest; the user-writable inputs left are Section 8 Known limits 7–9, 14 and 15."
- Task doc :70 "file checks and SHA-256 in the Helper's `platform/openconnect` (005's module);" → "file checks and SHA-256 in the Helper's `platform/copy_check.rs` (called by 005's `platform/openconnect` `verify()`), the install in `platform/copy_install.rs`;"
- Task doc :77-78 "Processes and IPC: unchanged; `OpenconnectUnavailable` gains `CopyInvalid` and `CopyCheckTimeout`." → "Processes and IPC: a one-shot Helper mode `helper --install-openconnect <absolute dir>` (root); messages unchanged; `OpenconnectUnavailable`'s reason `Pin` is replaced by `CopyInvalid`, and `CopyCheckTimeout` is added (`PROTOCOL_VERSION` stays 2, Known limit 11)."
- `app.md:187` (with row 14): "all three compiled out of release builds" → "all four compiled out of release builds".
- H6 / Notes: add requirements.md Open questions row 7's "Resolved (task 005: one root-owned copy … made at install from Homebrew …)". It is stale after 031; the orchestrator should amend the register: "(task 005, then 031: a root-owned copy of the bundled openconnect tree with a SHA-256 manifest, made by `helper --install-openconnect`)". Also interface spec :96 "openconnect path pinned and verified" for the A2 wording pass.

### F9 — [wording] Doc fix row 9: who runs the bundle step

- Row 9 new text → "`make helper-install`: runs `make bundle-openconnect` as you, then with sudo `helper-install.sh install --openconnect-dir target/release/openconnect-bundle`, which runs `helper --install-openconnect` with the installed Helper; `--test-version-wait` and the Homebrew staging go; the legacy `<id>.openconnect`, `.vpnc-script` and `.vpnc-wrapper` files are removed." (brew and install_name_tool must not run as root.)

## Human decisions H1–H6

| #                     | blocks the build?        | note                                                                                                                                                                                                                                        |
| --------------------- | ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| H1 minos              | no — build (a) (warn)    | Must be decided before 034 publishes a release: (a) ships an app that can't connect on macOS 13–25. Recommend (c) for 034 (build on the oldest supported host or raise `LSMinimumSystemVersion`); the check is a one-line warn→fail switch. |
| H2 licences           | no — build the map as P2 | Blocks a public release until a human accepts ADR 0014; G6 catches drift.                                                                                                                                                                   |
| H3 source offer       | no — build (a)           | Human confirms before release; (b) suggested for 034.                                                                                                                                                                                       |
| H4 library validation | no — build entitlement   | ADR 0015 needs human ratification. For ad-hoc signatures it is the same as no runtime, and it keeps check-release item 9 unchanged.                                                                                                         |
| H5 CA/priority files  | no — follow-up task      | Create it before 034. Also check whether 013's `--servercert` pin is always passed: if not, user-level malware can plant a CA and MITM the tunnel that carries the VPN password.                                                            |
| H6 spec text          | no — orchestrator/human  | Add requirements.md open question 7 and interface spec :96 (F8).                                                                                                                                                                            |

## Doc fixes rows

| row     | ruling                                                                                                                      |
| ------- | --------------------------------------------------------------------------------------------------------------------------- |
| 1       | accept (P5 justifies `Contents/Resources`)                                                                                  |
| 2       | accept                                                                                                                      |
| 3       | accept                                                                                                                      |
| 4       | accept                                                                                                                      |
| 5       | accept; replace "(ADR 0015 signs the binary with `disable-library-validation`)" with "(Known limit 7)", plus the F2 outcome |
| 6       | reject as written → F6 text                                                                                                 |
| 7       | accept with "Known limit 7" (F6)                                                                                            |
| 8       | reject as written → F7 text                                                                                                 |
| 9       | accept with F9 text                                                                                                         |
| 10      | accept (the "…" elisions keep the middle unchanged)                                                                         |
| 11      | accept                                                                                                                      |
| 12      | accept (029:44 matches)                                                                                                     |
| 13      | accept                                                                                                                      |
| 14      | accept + F8 "all three" → "all four"                                                                                        |
| 15–17   | accept                                                                                                                      |
| 18–20   | accept (implementer-owned text, exact at build)                                                                             |
| 21–23   | accept                                                                                                                      |
| 24      | accept                                                                                                                      |
| 25      | accept (orchestrator)                                                                                                       |
| missing | F7 frontmatter, F8 §1/§4c/app.md:187/register, F1 KLs in 029 §8 and threat-model                                            |

## Non-blocking notes

- accept: D10 no protocol bump (precedent 013/018/032; KL9/11). Flag: wire change without version.
- accept: §4c "the check runs in the Tunnel task": D11's worker thread awaited by the Tunnel task meets it.
- accept: D4 parent components of `src` are followed. The closed layout plus `nlink == 1` plus world-readable leaves no root-only file a user can graft in.
- accept: vpnc-script `HOOKS_DIR=/etc/vpnc` (root-owned; read the Homebrew script header only).

## Commands run

| command                                                                                                                                             | exit |
| --------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| git fetch origin                                                                                                                                    | 0    |
| git log / git rev-list --count HEAD..origin/dev (0)                                                                                                 | 0    |
| git show --stat 8b3c107; git diff c380704 HEAD --stat; git diff origin/dev...HEAD --stat                                                            | 0    |
| grep / sed over task doc, plan, app.md, requirements.md, spec, ADR 0013, 029, 034, tests/it/kill-openconnect.sh, packaging/helper-install.sh header | 0/1  |
| grep HOOKS_DIR in Homebrew vpnc-script (read only)                                                                                                  | 0    |
