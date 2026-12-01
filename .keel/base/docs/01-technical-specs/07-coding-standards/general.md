# Coding standards — general (all components)

Every agent and developer reads this file, plus the one for the component being changed, before
writing or reviewing code:

- `app.md` — the repo root (Rust native desktop / menu-bar app (macOS first): tray-icon + muda, eframe/egui windows, objc2 AppKit interop, security-framework Keychain, tokio; .app bundle, codesign + notarytool).

The walking-skeleton task (000) sets up each component's tools and folders to match its file.

Rules the tooling enforces are FAIL-level in review. Rules it can't enforce are listed here so
they're written down once.
The repo invariants in `CLAUDE.md` (Deny by default, Validate at the boundary, No personal data in logs, No secrets in code, Secure storage on device, Helper command set, VPN credentials only in the Keychain) always apply and
aren't repeated here.

## Repo layout

```text
./    app — tray-icon + muda, eframe/egui
docs/    specs, standards, backlog, task logs (map: docs/README.md)
.claude/    agents, skills, orchestration, hooks
```

Each component's own layout is in its standards file.

## Quality gate

Each component has one command, `make check` = lint + format check + type check + tests (or the
equivalent checks for its stack):

- `make check`

It must pass before every push. If a check can't run (missing tool, no database), that's not a
pass. It must also pass from a clean macOS/Linux clone — no git-ignored files (`.env`, installed
dependencies), no tools installed on the host. A gate that works only on the author's machine is a
failing gate.

## Git

- Branches: `task/<id>-<slug>`, cut from `dev`.
- Commits: Conventional Commits with the task id — `feat(api): add suspend endpoint (task 012)`.
  Types: `feat`, `fix`, `refactor`, `test`, `docs`, `chore`, `build`, `ci`.
- One logical change per commit. Don't mix formatting-only changes with behavior changes.
- Never commit secrets, `.env` files, or credentials. Commit `.env.example` with placeholder
  values instead.

## Naming

- Use the spec's terms in code, APIs, tables and UI: Profile, Agent, Helper, Session cookie, Tunnel, Connection state, Reconnect policy, Trusted network, Server fingerprint. Don't invent synonyms.
- Storage and language-specific naming: the component's standards file.

## Errors and logging

- Never log secrets, passwords, tokens, API keys, cloud credentials, or full request bodies that
  may contain them. Log ids, not personal data.
- Don't swallow exceptions. Either handle a known case or let it reach the error handler.

## Test checklist

"All test cases" means this list. Every task doc's Section 13 copies it, and every line gets tests
or `N/A — <reason>`. The reviewer FAILs a missing line or an `N/A` without a valid reason.

### Every task — positive

- **Happy path** for every Acceptance Criterion.
- **Roles** — every allowed role and permission level (and API key level, where keys exist).
- **State transitions** — every valid one.

### Every task — negative

- **Boundaries** — min, max, just over max, caps (the last allowed item works, the next one is
  refused).
- **Concurrency** — two real overlapping requests or sessions on separate connections, gated so
  they truly overlap, never run one after the other or simulated by writing the "in flight" state
  by hand; version / `If-Match` conflicts where the spec uses them.
- **External failure** — an external service error or timeout → a clean error, no partial state
  left behind.
- **Hostile shapes** (`security_sensitive` tasks) — every shape in the task doc's Section 8b is
  refused or filtered, at the unit level and through the full app.
- **Claims** — each absolute sentence the task adds to a doc, comment or docstring ("never",
  "always", "every", "fails closed") is cleared as _Claims and guards_ below says.

### Invariants

- **Deny by default** — - Each new entry point declares its permission; a test per role shows the allowed caller succeeds and every other caller (anonymous, other role, other tenant) is refused with nothing changed.
- **Validate at the boundary** — - Each new input has a schema with limits; a test sends wrong type, oversize, missing and extra fields and gets the documented error with nothing written.
- **No personal data in logs** — - Each new log, trace attribute or error report in the diff carries only ids and codes; a test or log assertion covers any path that handles personal data.
- **No secrets in code** — - `make security` (gitleaks) is clean; no secret reaches a log, response, client-side variable or test fixture in the diff; new settings appear in `.env.example` with placeholders only.
- **Secure storage on device** — - No new token or personal data stored outside secure storage or passed in argv/env; no cleartext traffic allowed; each new deep link, URL scheme or local IPC message has a validation test.
- **Helper command set** — Each new or changed command has tests for a malformed frame, an oversize frame, an unknown version and a wrong peer, each refused with nothing started.
- **VPN credentials only in the Keychain** — No credential appears in a Command argument list, environment, config file, log line or Debug output in the diff; a test asserts the built openconnect argv contains no secret and the redacted Debug output of every secret-holding type.
- The rules themselves: `AGENTS.md` → _Non-negotiable invariants_.

### Desktop

- **Core without the OS** — logic lives in OS-neutral code with unit tests that run on any
  machine; the platform module is a thin adapter tested through a fake.
- **UI states** — each menu item and window state the task names (enabled, disabled, checked,
  progress, error) is asserted from the state model, not by clicking.
- **UI thread** — slow work (I/O, IPC, subprocesses) never runs on the UI thread; a test with a
  stalled fake shows the UI stays responsive.
- **OS events** — sleep / wake, network change and a second launched instance each have a test
  where the task touches them.
- **Local IPC** — each message is refused when malformed, from the wrong peer or an unknown
  version, and nothing changed.
- **Secrets** — never in argv, env, logs or files; a test asserts the redacted log line.

### app (Rust native desktop / menu-bar app (macOS first): tray-icon + muda, eframe/egui windows, objc2 AppKit interop, security-framework Keychain, tokio; .app bundle, codesign + notarytool)

- Unit tests in the module (`#[cfg(test)] mod tests`), integration tests in the crate's `tests/`; each new parser or decoder of outside input has refused-input tests (malformed, oversize, unknown version) and a `proptest` round trip where encode/decode or ordering rules apply; unit tests touch no network and no real home directory.

- **Desktop** — state-model tests for each menu/window state the task names; app logic against fakes of the platform traits; each IPC message refused when malformed, oversize, of an unknown version or from the wrong peer; an OS event the task handles (sleep/wake, network change, second instance) has a test.

### How to write tests

- Name tests as behavior: "suspend returns 409 when already suspended".
- One behavior per test, Given/When/Then structure.
- Unit tests never call the network or external services. Integration tests use the real
  database; external services are faked at the client boundary. End-to-end tests (real stack)
  cover a few critical journeys and run outside `make check`. Which level each case belongs to:
  the component's standards file.
- Tests are deterministic: no sleeps, no dependence on wall-clock time or test order. A race is
  made deterministic with an event that holds one side until the other is waiting, not by running
  the two sides one after the other.
- A test proves what it asserts, not what its name says. A refused write asserts the stored rows
  are unchanged; a replay asserts the exact bytes and headers; a `404` asserts it matches the
  missing-resource response.
- Every test is seen failing before the fix (red → green). A test that never failed may not test
  anything. A `risk: low` task (`.claude/AGENT-RULES.md` → _Risk_) writes its feature tests
  alongside the code instead; a bug fix's regression test is still seen failing first.

## Claims and guards

The one copy of these rules; the agent files, `create-task` and the reviewer link here.

### Claims

- **Closed lists, never "any" or "every".** A task doc AC, a doc, a README, a code comment, a
  docstring or a log states what a mechanism covers as a closed list (the shapes, routes, files or
  cases it handles) and names the mechanism and the layer it works at. "Any form", "every file" or
  "never" over an open set is written only when the mechanism holds it by construction.
- **Each absolute sentence is cleared** one of three ways: a named test that proves it; a
  rewording that states the mechanism and its scope; or a _Known limits_ entry written where the
  claim is. A limit written elsewhere doesn't count.
- **The claims list.** The claims scan lists each added prose line of the diff that holds one of
  its words (a closed word list; a term split by a line wrap is not listed). It runs for code,
  docs-only and agent-file diffs alike. It is a list, not a gate: the implementer records
  `line | cleared by` for each line in the impl log, and the reviewer re-checks each one.
- The same rule binds what the implementer writes (docs, READMEs, comments, docstrings) as what
  `create-task` writes in the ACs.

### Guards

A guard is any check that refuses something (a tenant filter, an auth check, a lint boundary, a
header or input filter, a test-time guard).

1. **Enforce by construction first:** a type that only accepts the allowed values, a lint rule on
   imports, a removed capability (the function or permission doesn't exist), a database
   constraint.
2. **If a check is still needed, it reads parsed structure,** never text: an AST lint rule, the
   compiler or type checker, the language's own parser, a tool's machine-readable output. Never a
   regex or grep over source.
3. **Each guard states** a one-sentence invariant, a threat-model line (what it protects against,
   and what it doesn't), a closed allow-list of what passes, and a test that an unknown construct
   is refused.
4. **Never extend a text guard twice.** When a text or regex guard is bypassed, the next fix
   changes the approach (rule 1 or 2, or a closed list with stated limits), not the pattern.
   Extending one costs review round after review round.
5. **The default branch refuses.** The allow-list in rule 3 lists what **passes**, never what the
   guard inspects. Whatever the guard does not positively match on that list fails, including a
   construct its detectors don't classify at all (a look-alike from another module, a
   parameterized or subclassed form, a type it has never seen). A guard that recognises some bad
   shapes and lets the rest through is fail-open, whatever its docs say: each new shape a reviewer
   finds is then another round. The unknown-construct test uses a construct defined in the test
   itself, so no detector can know it.

## What reviews keep finding

These misses come up again and again; check each one before you push. The checklist lines above and
the agent instructions cover them, so this is a reminder, not a separate rule.

| Miss | Check |
| --- | --- |
| A "fails closed" guard broken by a shape nobody tried (raw queries, bulk writes, a join, a relationship move, an alias import) | Attack your own guard; list the shapes in §8b |
| An AC or checklist line claimed but no test really proves it (deferred, manual, implicit, wrong test) | Read what each test asserts |
| Docs or docstrings promising more than the code does ("never", "every") | A test per absolute claim, or reword it |
| Concurrency tested one after the other, or simulated | Real overlapping connections |
| A gate that passes only on the author's machine (exec bit, ignored `.env`, host tools) | Clean-clone run |
| A merged task's hook, middleware or helper not considered | §9b, and test against current `dev` |
| Task doc QA notes or contracts contradicting the ACs | Consistency pass before acceptance |
