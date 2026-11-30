# 028 — review round 1, security pass

verdict: PASS
mode: security
pass_sha: 282da3b7511cb34eced5caeb0c6c46ac93eec756

Scope: security surface only (reviewer-rare.md → _Security pass_): the outbound `xcrun notarytool`
call, the handling of `SIGN_IDENTITY` / `NOTARY_PROFILE`, and the guards (credential gate, walk_bundle
code-kind guard, precheck-before-upload, notarize `Accepted`-only gate, check-release items).
Checks a–g and 4.1–4.2 not run (the normal reviewer does them). Full gate not run, by policy; run
level quick: no preflight, baseline or test-related. 4.0 reuse check not run (security mode skips 4.1–4.2).

## Findings

None blocking.

## Probes

| id    | shape                                                                            | result                                                                                                                       |
| ----- | -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| S1    | sign.sh --adhoc, `Contents/MacOS/sh -> /bin/sh`                                  | exit 1, "invalid destination for symbolic link"                                                                              |
| S2    | symlink inside the bundle (`h2 -> helper`)                                       | exit 0 (allowed, sealed)                                                                                                     |
| S3    | dir symlink out (`Resources/lib -> /usr/lib`)                                    | exit 1                                                                                                                       |
| S4    | relative escape `../../../x`                                                     | exit 1                                                                                                                       |
| S5    | setuid data file, no exec bit                                                    | exit 0, sealed as data (KL3)                                                                                                 |
| S6    | Mach-O with mode 0644 in Resources                                               | signed alone, flags `adhoc,runtime`                                                                                          |
| S7    | `helper` replaced by a symlink to /bin/sh                                        | exit 1                                                                                                                       |
| C1    | check-release release --app on an ad-hoc app                                     | fails "ad-hoc signature in a release" for each code file (blocks upload)                                                     |
| C2    | helper bytes changed after signing                                               | fails deep verify and per-file verify                                                                                        |
| C3    | helper re-signed without runtime, app re-sealed                                  | fails "no hardened runtime flag"                                                                                             |
| C4    | data file added after signing                                                    | fails deep verify                                                                                                            |
| N1    | stub notarytool `Accepted`, exit 0                                               | exit 0, one staple                                                                                                           |
| N2    | `Accepted` with exit 1                                                           | exit 1, no staple                                                                                                            |
| N3    | `accepted` (lower case)                                                          | exit 1, no staple                                                                                                            |
| N4    | status nested under `result`                                                     | exit 1, "unreadable"                                                                                                         |
| N5    | status with ANSI escape                                                          | exit 1, shown as "unreadable" (no terminal injection)                                                                        |
| N6    | id `$(touch /tmp/pwn)`                                                           | not UUID: prints the `history` hint only, nothing ran (/tmp/pwn absent)                                                      |
| N7    | NOTARY_PROFILE `a b;$(id)`                                                       | passed as one argv element; echoed `%q`-quoted; not evaluated                                                                |
| N8    | status is an array                                                               | exit 1                                                                                                                       |
| N9    | `Accepted ` (trailing space)                                                     | exit 1                                                                                                                       |
| N10   | .dmg path is a symlink                                                           | refused before xcrun                                                                                                         |
| N11   | empty NOTARY_PROFILE                                                             | exit 1 before xcrun                                                                                                          |
| R1–R4 | release.sh with no / `-` / empty credentials (stub PATH)                         | exit 1, 0 tool calls, each missing one named                                                                                 |
| R5    | SIGN_IDENTITY=" " (whitespace)                                                   | passes the credential gate; codesign then fails, and the precheck (Developer ID + timestamp) blocks before any upload anyway |
| G     | diff grep for password / apple-id / api key / token in packaging, Makefile, docs | only "no password" statements; notarytool uses `--keychain-profile` only                                                     |

## Notes (non-blocking)

- accept: check-release item 9 checks that each code file has a "Developer ID Application:" authority but not that all of them share one TeamIdentifier. sign.sh signs every file with the one SIGN_IDENTITY, so they match by construction. The Helper's release peer check (team id) would make a mismatch visible. If 029/034 add pre-signed third-party code, a one-team check could be added then.
- accept: a whitespace-only SIGN_IDENTITY passes `check-credentials` (R5). It fails at codesign and in the precheck before any upload, so nothing is uploaded.
- note (normal reviewer's domain, not security): README "a rejected or timed-out one prints the `xcrun notarytool log <id> …` command" leaves out the `history` fallback for an id that is not UUID-shaped (KL10). It is true for real Apple answers, which always carry a UUID.
- Entitlements files are unchanged and empty: no `get-task-allow` or `disable-library-validation`. Everything is signed with `--options runtime`.

## Commands run

| command                                                            | exit                                |
| ------------------------------------------------------------------ | ----------------------------------- |
| `git fetch origin`                                                 | 0                                   |
| `git diff origin/dev...HEAD` (packaging, Makefile, README, app.md) | 0                                   |
| sign.sh --adhoc probes S0–S7 (temp dir)                            | per table                           |
| check-release.sh --app probes C1–C4                                | 1 (expected)                        |
| notarize.sh probes N1–N11 (stub xcrun)                             | per table                           |
| release.sh probes R1–R5 (stub PATH)                                | 1 (expected)                        |
| `node scripts/claims-scan.mjs`                                     | 0                                   |
| `make security`                                                    | 0 (`security: all scanners passed`) |
