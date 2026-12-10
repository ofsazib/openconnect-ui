verdict: FAIL
mode: plan
pass_sha: c2c66a86dd8914aa06244d4763404554cc1ed0fe

# 051 — plan review, round 1

Scope: task doc, `051-log-plan.md`, ADR 0020, NFR-PLAT-004 / NFR-TEST-001 rows, `general.md` →
_Claims and guards_. Plan mode: no source code, tests, `make` targets or probes (manifest file
listings only, to check two plan claims: core's `syn` dev-dep, the cask's source location).
Full gate not run, by policy (plan mode).

## Checklist

| item                            | result                                                                                         |
| ------------------------------- | ---------------------------------------------------------------------------------------------- |
| 1 Threat model / refusal shapes | FAIL — F1 (AC1's OS-API rule has no permanent parsed guard; G1 covers only cfg/consts)         |
| 2 Kinds                         | FAIL — F1 (path roots / `extern` blocks are kinds AC1 names that G1 doesn't classify), F2 (pf) |
| 3 Locks                         | N/A — no locks added or changed                                                                |
| 4 AC → test rows                | FAIL — F4 (C1 data-loss safety unstated), F7 (T15 misses the cask source)                      |
| 5 Known limits                  | pass, apart from F2 (deviation from AC1 stated only as Known limit 11)                         |
| 6 Siblings                      | FAIL — F3 (G2: Helper/Agent entry points and workspace binaries not a closed list)             |
| 7 Doc fixes                     | FAIL — F6 [wording] (D1 misses §1, §2, §13 sites; §2 TrayUi "popover vs menu")                 |
| 8 Outbound order                | N/A — no outbound calls or jobs                                                                |
| 9 Known traps                   | pass — no stale text                                                                           |
| Self-review                     | items 1, 2, 6, 7 marked pass fail as F1, F2, F3, F6                                            |

## Findings (most severe first)

### F1 — AC1 "no OS API call outside platform/" has no permanent parsed guard in `make check`

- Plan Guards G1, Test Table row "AC1 OS calls only in platform/". G1 refuses only cfg predicates and
  `consts::{OS,FAMILY}` paths. The AC1 rule itself (no objc2 / security-framework / xpc / FFI use
  outside `platform/`) is checked by (a) a one-off reviewer `rg` (a regex over source, `general.md`
  Guards rule 2) and (b) `make linux-check` (Docker, outside `make check`, Known limit 2). The plan
  admits G1's real-tree test is not red today for the actual violations (`ui/tray.rs` objc2,
  xpc-probe `extern "C"`): "caught by T14".
- A later task adding `objc2::…` in `ui/` or an `extern "C"` block in shared code passes `make check`.
- Fixed looks like: G1 already parses every path and `use` leaf; outside platform files also refuse
  (a) a path or `use` whose first segment is a crate in that crate's `cfg(target_os = "macos")`
  dependency table (from the same `cargo metadata` G3 reads; the set is closed because G3 pins the
  tables), (b) any `extern` block (`ItemForeignMod`) and any `#[link]` / `#[link_name]` attribute.
  T2 table gains these rows with a crate name defined in the test; AC1 row cites G1 for the claim,
  the `rg` stays as reviewer evidence only. Class: a guard that checks a neighbour of the claim.

| shape outside platform/                                   | caught by make check under the plan? |
| --------------------------------------------------------- | ------------------------------------ |
| `use objc2::MainThreadMarker;`                            | no (only linux-check)                |
| `objc2_app_kit::NSWorkspace::sharedWorkspace()` full path | no                                   |
| `extern "C" { fn xpc_… }`                                 | no                                   |
| `security_framework::passwords::get_generic_password(..)` | no                                   |
| `use block2 as b; b::…` (alias)                           | no                                   |
| `#[cfg(target_os = "macos")] fn a(){}`                    | yes (G1)                             |

### F2 — Helper macOS modules (pf …) compiled ungated on Linux, against AC1's wording; no doc fix row

- AC1: "Every OS API call (… pf …) sits under `cfg(target_os = "macos")` in a `platform/` adapter."
  Plan Design (Helper) and Known limit 11 keep `pf`, `copy_install`, `installed_by`, `removal`,
  `state_file` … compiling on Linux, unreachable behind G2's gate. That is a deviation from an AC,
  recorded only as a known limit (checklist item 7 requires a Doc fixes row with exact text).
- Fixed looks like: either gate the macOS-specific Helper modules (at least `pf`) under macOS cfg,
  or add an orchestrator doc-fix row for AC1, e.g. old `sits under \`cfg(target_os = "macos")\` in a
  \`platform/\` adapter`→ new`sits in a \`platform/\` module: the bindings (objc2,
  security-framework, xpc, SMAppService, CoreWLAN, NSWorkspace) under \`cfg(target_os = "macos")\`;
  the Helper's POSIX modules (incl. \`pf\`, which runs \`/sbin/pfctl\` as a subprocess) compile on both
  OSes and are unreachable on Linux behind the start gate (051 Known limit 11)`. The orchestrator
  rules which.

| shape                                              | stated?           |
| -------------------------------------------------- | ----------------- |
| `pf` (named in AC1)                                | Known limit only  |
| `copy_install` / `installed_by` (`/Library` paths) | Known limit only  |
| `removal`, `state_file`                            | Known limit only  |
| `openconnect` (pinned macOS path)                  | Known limit 10/11 |
| `ifaces`, `process` (POSIX)                        | fine as POSIX     |

### F3 — G2 / Linux smoke: entry points and binaries are not a closed list

- G2 gates `start()` and `install_openconnect()`; Siblings names `lib.rs, server/`. The plan doesn't
  list every Helper CLI mode (clap) nor every Agent mode (`--ping-helper`, `--self-test-quit`,
  `--self-test-popover`, the uninstall path, any other flag) nor every workspace binary built on
  Linux (`helper`, `agent`, `ocui`, test-support `fake-openconnect`, `helper-imports`, `xpc-probe`)
  with its Linux outcome. An unlisted Helper mode reaching `pf`/`/Library` code as root on Linux
  would be G2's fail-open.
- Fixed looks like: a closed table "binary | mode/flag | Linux outcome | test (G4 / T14 row)"
  derived from the clap definitions, with "any other flag → clap error" as the default row; every
  Helper mode either behind `serve_supported()` or shown not to touch the POSIX modules.

| sibling                                        | in plan?                    |
| ---------------------------------------------- | --------------------------- |
| helper default (serve)                         | yes                         |
| helper `--install-openconnect`                 | yes                         |
| other helper modes (if any)                    | not listed                  |
| agent `--self-test-*`, uninstall flow on Linux | not listed                  |
| `ocui` CLI commands                            | only "T14 step 1" (compile) |
| test-support bins on Linux                     | xpc-probe only              |

### F4 — D2 / C1: `delete_all_items` against service = bundle id needs a stated scoping proof

- C1 runs `delete_all_for_profile` and `delete_all_items` through `KeychainStore::in_file(throwaway)`
  with the production service (= bundle id). If any query in that adapter is not scoped to the file
  keychain (legacy keychain search list), the contract test deletes the developer's real VPN
  credentials on every `make check`. With a test service name (task doc AC3) an escape would only
  hit test items; D2 removes that margin without saying why it's safe.
- Fixed looks like: the C1 row names the existing test(s) that already run `delete_all_items` (and
  `get`) on `in_file` and prove scoping (e.g. a planted item in a second throwaway file survives),
  or C1 adds that assertion itself: two throwaway files, items in B survive operations on A. Then D2
  can be applied. Class: destructive test step against a production-named store.

| step                      | escape impact with bundle-id service          |
| ------------------------- | --------------------------------------------- |
| `get` missing             | reads real item (false result)                |
| `set`                     | writes to real keychain                       |
| `delete_all_for_profile`  | deletes a real profile's items if ids collide |
| `delete_all_items`        | deletes every real item                       |
| `set_cookie` / `set_totp` | overwrites real items                         |

### F5 — `make linux-check` uses the current Docker context; must pin Kiri

- Plan Design "Linux check" and step 9: "the `docker` CLI's current context, so `DOCKER_CONTEXT=kiri`
  works". Project rule: Docker runs on the Kiri context, never OrbStack. A developer or agent running
  `make linux-check` without the variable uses whatever context is current.
- Fixed looks like: `scripts/linux-check.sh` sets `DOCKER_CONTEXT="${DOCKER_CONTEXT:-kiri}"` (or
  `docker --context kiri`), refuses a context named `orbstack` with a one-line error and exit 2, and
  the app.md D4 text says so.

| shape                           | plan result      |
| ------------------------------- | ---------------- |
| no variable, current = orbstack | runs on OrbStack |
| no variable, current = kiri     | ok               |
| `DOCKER_CONTEXT=kiri`           | ok               |
| `DOCKER_CONTEXT=orbstack`       | runs on OrbStack |
| `DOCKER_HOST` set               | bypasses context |

### F6 — [wording] D1 misses the other "returns Unsupported" sites and §2's TrayUi

- D1 rewords §8 only; the same claim is in §1, §2 and §13; §2's "TrayUi (popover vs menu)" is
  deferred by Known limit 9 with no doc-fix row. Exact rows to add (task doc, orchestrator):
  - §1: `and a Linux stub that returns \`Unsupported\``→`and a Linux stub that returns \`Unsupported\` (or, inside a port trait with a fixed error enum, the port's existing refusing value; 051-log-plan.md stub table)`
  - §2: `Linux stubs behind \`#[cfg(target_os = "linux")]\` returning \`Unsupported\` (no Linux behaviour yet).`→`Linux stubs behind \`#[cfg(target_os = "linux")]\` returning \`Unsupported\` or the port's existing refusing value (no Linux behaviour yet).`
  - §2: `\`TrayUi\` (popover vs menu)`→`\`TrayUi\` (the platform module's main-thread items; the popover-vs-menu choice is task 054's)`
  - §13: `When any port method is called, Then it returns \`Unsupported\`.`→`When each stub item in 051-log-plan.md's stub table is called, Then it returns that row's value (\`Unsupported\` or the port's refusing value), never panics.`

### F7 — T15 misses the cask's source

- AC6: "the cask … unchanged". T15 diffs `.github/workflows/release.yml packaging/`; the cask is
  rendered by `scripts/release/{render-cask.mjs,local-cask.mjs,cask-source-check.rb,cask-sudo-check.mjs}`
  (no cask file under `packaging/`). Fixed: T15 command adds `scripts/release/`.

## Non-blocking notes

- accept: G4 text "an item no test calls is dead_code" — rustc's dead_code doesn't flag unused
  trait-impl methods; the per-row assertions in `linux_tests.rs` are the real mechanism. Reword G4
  mechanism to say so (implementer, in the plan fix).
- accept: C2 (Helper ping over XPC) — the row should say whether it runs in `make check` or skips
  without a launchd login session; a silent skip is not AC3 evidence.
- accept: Known limit 6 (G7 macOS-only) — Linux ships nothing in 051; name task 053 as the one that
  restates G7 for the Linux transport.
- accept: Known limit 7 (`NotRespondingAlert` per OS) — drift only checkable by linux-check
  (Known limit 2); fine for a stub.
- defer (054): `deny.toml` graph targets are Apple-only, so Linux-only transitive crates
  (accesskit_unix/zbus via the untargeted `accesskit_winit`) aren't license/advisory-checked.

## Orchestrator questions

- D1: apply, extended with F6's §1/§2/§13 rows.
- D2: apply only after F4 is closed (scoping proof named in C1); until then keep AC3 as written.

## Commands run

| command                                    | exit |
| ------------------------------------------ | ---- |
| git fetch origin                           | 0    |
| git status --short                         | 0    |
| git log -1 --format=%H                     | 0    |
| git ls-files (cask / brew-lock, p05-linux) | 0    |
