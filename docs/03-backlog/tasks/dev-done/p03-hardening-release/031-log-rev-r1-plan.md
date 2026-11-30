# 031 — review round 1 (plan)

verdict: FAIL
mode: plan
pass_sha: cbfcc2598826cb332b03d4cf3e98b8fff37ea451

Plan review per `.claude/reviewer-rare.md` → _Plan review_: no code, tests, probes or `make` targets.
Full gate not run, by policy. Branch is 2 commits behind `origin/dev` (docs only: tasks 030.01/030.02,
spec A1, ADR 0012); used here only because it changes the ADR number (F2).

## Checklist

| item                            | result                                                                                                |
| ------------------------------- | ----------------------------------------------------------------------------------------------------- |
| 1 Threat model / refusal shapes | FAIL: F1 (the stage copy reads user-controlled paths as root; unlisted source kinds)                  |
| 2 Kinds closed                  | FAIL: F1 (hard link, swap-after-lstat, FIFO, file flags, xattrs), F4 (licence expressions open)       |
| 3 Locks                         | FAIL: F3 (the D7 permit can't be moved into the worker as written)                                    |
| 4 AC → test rows                | pass: AC1–7, §8, §8b (7 shapes), §9b, §13 (6) each have a row; §11 N/A holds (human QA, Developer ID) |
| 5 Known limits                  | pass (KL4 needs a human decision, see rulings)                                                        |
| 6 Siblings                      | FAIL: F5 (`make helper-uninstall` / uninstall path not listed for the new stage dir)                  |
| 7 Doc fixes                     | FAIL: F2 (ADR 0012 taken on dev), F6 (task doc §9b site missing), F7 (KL4 wording)                    |
| 8 Outbound order                | N/A — no network call or job                                                                          |
| 9 Stale text                    | pass                                                                                                  |

Self-review rows 2, 3, 6, 7 marked pass; each fails here (F1/F4, F3, F5, F2/F6).

## Findings (most severe first)

### F1 — The root stage copy reads user-controlled bundle paths: arbitrary root-only file read, permanent Busy, stuck stage (blocking, security)

Plan D1/D7, `platform/bundled.rs` row: "source checks (lstat …) → stage (remove, `create_dir` 0755 ×4,
`fs::copy`, `lchown`, `chmod 0755`, …)". The checks are on the path, then root copies the path again;
the stage is removed only at the _start_ of the next verify. The threat model (user-writable bundle)
lets the user change the source between lstat and copy, or plant shapes lstat accepts. Root then
clones the target into `/Library/PrivilegedHelperTools/<id>.openconnect.d/` and `chmod 0755`s it; the
signature check fails, but the world-readable copy stays until the next verify.
Class: a path-based read-after-check of user-writable input by root; the guard's closed source-kind
list lacks the kinds below.

| shape                                                                                      | result under the plan                                                                      |
| ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------ |
| `lib/x.dylib` swapped to a symlink → `/etc/master.passwd` after lstat (`fs::copy` follows) | root-only file copied, made 0755, left on disk                                             |
| `lib/x.dylib` a hard link to a root-only file on the Data volume (lstat: regular, small)   | same, no race needed (nlink not checked)                                                   |
| `lib/` dir swapped to a symlink after the dir lstat (`read_dir` follows)                   | copies from anywhere                                                                       |
| entry swapped to a FIFO after lstat (`File::open` blocks before the is_file check)         | worker never returns; permit held for ever; every later verify `Busy` until Helper restart |
| source with `uchg` flag (clonefile keeps BSD flags)                                        | next verify's "remove stage" fails → `Stage` on every connect                              |
| source with `com.apple.quarantine` / any xattr                                             | copied onto a root-executed file (only `com.apple.cs.*` is needed)                         |

Fixed looks like (plan text to add in D1, G1 and the `bundled.rs` row): walk from the app root with
dirfds opened `O_DIRECTORY|O_NOFOLLOW`; open each entry `openat(O_RDONLY|O_NOFOLLOW|O_NONBLOCK)`;
`fstat` the fd: regular, `st_nlink == 1`, size ≤ `MAX_BUNDLED_FILE`, else `BundleReason`; copy at most
the cap from the fd into `O_CREAT|O_EXCL` files mode 0600 inside a stage created 0700; copy only a
named closed list of `com.apple.cs.*` xattrs (each size-capped); no flags; on any failure remove the
stage before returning; set the 0755 modes only after every check passed. New T12/T15 rows: hard link
(`nlink 2`, test-made) → refused; symlink and FIFO swapped in by the copy hook → refused within the
deadline and the permit released (a following verify is not `Busy`); `uchg` source → next verify Ok;
quarantine xattr on source → absent on stage; any failure → no stage dir left. Needs permanent test.

### F2 — [wording] ADR 0012 is already taken on `origin/dev`

`origin/dev` has `decisions/0012-xpc-mach-service-for-helper-ipc.md` (653c055, merged after this
branch was cut). Next free: **0013**. Replace in `031-log-plan.md`: :26 "**0012**" → "**0013** (0004
and, on dev, 0012 are taken)"; :41, :42, :248, :267 "ADR 0012" → "ADR 0013"; :44 "ADR **0012**
`0012-bundle-lgpl-openconnect.md`" → "ADR **0013** `0013-bundle-lgpl-openconnect.md`"; :65
"`decisions/0012-bundle-lgpl-openconnect.md`" → "`decisions/0013-bundle-lgpl-openconnect.md`"; :110
"ADR 0012 link" → "ADR 0013 link"; :116 "T43 `adr_0012_linked` | `decisions/0012-…`" → "T43
`adr_0013_linked` | `decisions/0013-bundle-lgpl-openconnect.md`"; Doc fixes :229 new text "ADR 0013
(`…/decisions/0013-bundle-lgpl-openconnect.md`)", :231 "ADR 0013 exists", :234 "ADR 0013", :244 "row for
0013"; :287 "0004 → 0012" → "0004 → 0013 (0012 taken on dev)". Merge `origin/dev` before writing the ADR.

| shape                              | result                    |
| ---------------------------------- | ------------------------- |
| 0004                               | taken (egui fonts)        |
| 0012                               | taken on origin/dev (XPC) |
| 0013                               | free                      |
| README row                         | must follow 0012's row    |
| D10/D11 strings checked by T37/T38 | must say 0013             |

### F3 — D7 permit: `std::sync::MutexGuard` is `!Send`, cannot be "moved into the worker"

Plan D7: "a `static` `Mutex<()>` taken with `try_lock` and moved into the worker". Doesn't compile;
an implementer will improvise (e.g. lock inside the worker, which loses the at-once `Busy`).
Replace in D7: "(a `static` `Mutex<()>` taken with `try_lock` and moved into the worker)" → "(a
`static BUNDLE_CHECK_BUSY: AtomicBool`; `compare_exchange(false, true)` on the calling thread, failure
→ `Bundle(Busy)`; success yields a `Permit` value (`Send`) moved into the worker, whose `Drop` stores
`false`)". T16 unchanged. Class: lock design. Siblings: no other lock is taken under it (checked: the
only other order is the Tunnel slot, outer).

### F4 — Licence kinds are an open set: any non-empty Homebrew licence is shipped

D10: "empty or `null` licence → exit 1" is the only licence check; app.md:204 "anything else needs an
ADR". A Homebrew upgrade (§8 edge case) can add a dependency under a licence ADR 0013 never covered,
and it ships with a `THIRD-PARTY.md` row. gnutls already reports `LGPL-2.1-or-later AND GPL-3.0-only`.
Fixed: a committed closed list of accepted SPDX expressions (e.g. `packaging/bundled-licences.txt`,
each one named in ADR 0013 with why it may ship); the copy step and check-release item 15 refuse any
other expression with exit 1 naming formula and expression; T37 row: stub `"license":
"AGPL-3.0-only"` → exit 1; T38 row: a `THIRD-PARTY.md` licence outside the list → item 15 fails.
Whether `… AND GPL-3.0-only` may ship is a human decision (ADR content).

| shape                                               | result under the plan         |
| --------------------------------------------------- | ----------------------------- |
| `null` / empty                                      | refused                       |
| `AGPL-3.0-only`                                     | shipped                       |
| `LGPL-2.1-or-later AND GPL-3.0-only` (gnutls today) | shipped, no ADR line required |
| `GPL-3.0-only` on a lib                             | shipped                       |
| unknown string `Proprietary`                        | shipped                       |

### F5 — Sibling missing: uninstall leaves the root-owned stage on disk

The stage `/Library/PrivilegedHelperTools/<id>.openconnect.d/` is new root-owned stored data. Its
cleanup siblings are not listed: `make helper-uninstall` (Makefile:168, removes "binary, plist,
openconnect and vpnc-script copies, vpnc-wrapper and socket directory") and 029's SMAppService
unregister. Fixed: Siblings rows for both; `helper-uninstall` removes the stage dir (+
`app-make.test.mjs` assertion, Makefile:168 help text); 029 gets a known-limit/follow-up line.

| sibling                       | listed?   |
| ----------------------------- | --------- |
| `make helper-uninstall`       | no        |
| 029 unregister / app deletion | no        |
| `make helper-install`         | yes       |
| start.rs / probe.rs           | yes       |
| SSO launcher                  | yes (KL8) |

### F6 — [wording] Doc fixes miss task doc §9b

Task doc :122-123 "005's pinned paths and `verify()`: release builds switch to in-bundle paths and
signature checks; dev builds unchanged (both paths tested)." → "005's pinned paths and `verify()`:
team-id builds copy the bundled files into the root-owned stage
`/Library/PrivilegedHelperTools/<bundle id>.openconnect.d/` and run them after a signature check of
each staged copy; dev builds unchanged (both paths tested)." Add as a Doc fixes row.

### F7 — [wording] Known limit 4 is garbled

Plan :199-201 "the bundled openconnect runs only on macOS at or above the build host's version, below
the app's 13.0;" → "the bundled openconnect runs only on macOS at or above that `minos` (26.0 from
this host's bottles), so a release built here cannot connect on macOS 13.0–25.x, which the app
otherwise supports;".

## Rulings on the implementer's questions

1. D1 stage copy instead of in-bundle paths: **accept** the design (in-place check-then-exec is a real
   race, and the stage path solves the `/bin/sh -c` charset issue); Doc fixes rows 1 and 5 plus F6. The
   copy mechanics must change per F1 (blocking).
2. ADR number: **0013**, not 0012 (F2, wording).
3. §11 QA note: **accept** Doc fixes row 8 as written (`reason=signature_invalid` matches D6 +
   `SignatureFailure::kind()` for `Invalid`); human-run, needs a Developer ID.
4. KL4 (`minos 26.0` vs macOS 13): **needs a human decision** before 034: (a) keep a warning, (b) make
   check-release item 15 fail when bundled `minos` > the app's `LSMinimumSystemVersion`, or (c) raise the
   app's minimum / build on an older host. Reviewer recommends (b): a warning lets a release ship that
   refuses every connect on 13–25. Wording fix F7 either way.
5. SSO launcher (020) follow-up: **defer** to a named follow-up task (e.g. 031.01 "SSO sign-in runs the
   bundled openconnect in release installs"), to be created by the orchestrator; it should block 034
   (no SMAppService install has `/Library/PrivilegedHelperTools/<id>.openconnect`). KL8 accepted.
6. KL9 until 029: **accept** — 029 depends on 031 (and 030.01), so it cannot come first; dev builds are
   untouched by D5.

## Notes (non-blocking)

- accept: §4c "bounded at 5 s" — stage+signatures 5 s plus the pre-existing `--version` 5 s; fine, but
  say so in the app.md Doc fix text (a wait bound).
- defer (human): the spec now has an amendment table (A1 on dev); the NFR-PLAT-002 change could be
  amendment A2 instead of "the spec's next version" — human decision.
- accept: scripts signed by xattr in `Contents/Helpers` — notarization/transport keeping xattrs is a
  human QA item (Developer ID build).

## Commands run

| command                                                                                          | exit |
| ------------------------------------------------------------------------------------------------ | ---- |
| `git fetch origin`                                                                               | 0    |
| `git ls-tree --name-only origin/dev docs/01-technical-specs/01-architecture/decisions/`          | 0    |
| `git ls-tree --name-only HEAD docs/01-technical-specs/01-architecture/decisions/`                | 0    |
| `git rev-list --count HEAD..origin/dev`                                                          | 0    |
| `git diff --stat HEAD...origin/dev`; `git diff HEAD...origin/dev -- docs/…`                      | 0    |
| `git show origin/dev:…/0012-xpc-mach-service-for-helper-ipc.md`; `git show origin/dev:…/029-…md` | 0    |
| `git grep -n "helper-uninstall\|PrivilegedHelperTools" origin/dev -- Makefile`                   | 0    |
| `git grep -n exacl HEAD -- '*.toml'`; `git show HEAD:crates/core/src/ipc/peer.rs`                | 0    |
