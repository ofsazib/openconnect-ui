# Stack checks (reviewer check g)

Read only the section of each app the diff touches (`grep -n '^## ' .claude/stack-checks.md`, then
that section). Each line that applies is checked on the branch, not read off the diff; a broken one
is a finding.

## app

Diff in the app.

- `make security` passed: no new gitleaks, cargo-audit, cargo-deny, osv-scanner or semgrep finding; every `#[allow]`, `nosemgrep` or `deny.toml` exception names the rule and a reason.
- Rust safety: no new `unwrap`/`expect`/`panic!` outside tests without a proven invariant; every `unsafe` block has a `// SAFETY:` comment and the PR flags it; no secret reaches `Debug`, `Display`, a log or argv; no blocking call in async code; new dependencies come from `[workspace.dependencies]`.

- OS calls only in `platform/` behind a trait, `core` free of platform crates; AppKit and tray objects touched only on the main thread; nothing slow (I/O, IPC, subprocess, Keychain) on the UI thread; secrets only via the Keychain and never in argv, env, config files or logs; helper IPC keeps its peer check, version check and fixed command set; entitlements and `LSUIElement` unchanged unless the task says so.

Plus every rule of the touched app's standards (`docs/01-technical-specs/07-coding-standards/<app>.md`) that its tooling enforces.
