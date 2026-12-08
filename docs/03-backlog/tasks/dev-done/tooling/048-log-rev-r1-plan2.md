# 048 — review round 1 (plan re-check)

verdict: FAIL
mode: plan
pass_sha: c19d78f6468bade0810f25ace6c097d6491cf187

Plan re-check (reviewer-rare _Plan review_ → _Re-check_). No code, tests, probes or make targets
were run. The full gate was not run, by policy. `run: quick`, so no preflight, baseline or
test-related ran. Homebrew facts were checked by reading the installed Homebrew source
(`/opt/homebrew/Library/Homebrew`), read-only.

## Re-check of r1 findings and notes

| item                                            | status           | evidence                                                                                                                                                                                                                                                                                                                                                               |
| ----------------------------------------------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 (G1 scope)                                   | **partly fixed** | The new `cask-sudo-check.mjs` walks the whole artifact list against a closed key list and a closed sudo-entry list. T16 has one red row per stanza named in r1, and T17 covers the CI wiring. But the check still sees only entries that carry a `"sudo": true` field, and only `casks[0].artifacts`, while G1's invariant and threat line claim every stanza. See F4. |
| F2 [wording]                                    | fixed            | Task doc §2, §4c, §8, AC 4 and plan K5 hold the r1 text word for word. Spec A7 row ends "; the cask needs sudo rights to install".                                                                                                                                                                                                                                     |
| F3 [wording]                                    | fixed            | §2 root sub-bullet, AC 5 and §13 Refusals hold the r1 text.                                                                                                                                                                                                                                                                                                            |
| N1                                              | taken            | Architecture `app-helper-install.sh` bullet; D5 header text.                                                                                                                                                                                                                                                                                                           |
| N2                                              | taken            | K8.                                                                                                                                                                                                                                                                                                                                                                    |
| Rulings §8c                                     | consistent       | C1+C2: §3 lifted for install.sh only (D4 applied), G2, T3–T7. C5: K1, §8, spec A7 row. C6: AC 4 is `brew install` only, K2/K5, §4c, §8. Register rows FR-UPD-001 and NFR-PKG-001 are set to 048/Planned, with a Change log line.                                                                                                                                       |
| Scope: release.yml edit + `cask-sudo-check.mjs` | **in scope**     | AC 1 names "`brew style`/`brew audit --cask` in the existing release checks", and the edit adds two lines to that same AC 3 step. It is option (a) of the r1 F1 fix. §3 doesn't exclude workflows, and §9b's "extend, don't rewrite" holds (both jobs keep `dry-cask.steps == cask.steps`).                                                                            |

## Findings (most severe first)

### F4 — G1's whole-cask check misses root-running uninstall/zap directives and OS/arch-gated artifacts (checklist 1, 2, 6; residual of F1)

- Where: plan _Guards_ G1 (invariant "In the whole rendered cask, the only sudo-bearing artifacts
  are …"; threat line "a root command … in any stanza"), the _Architecture_ `cask-sudo-check.mjs`
  bullet, K9, the _Siblings_ root-capable row, and Self-review item 1 (marked pass).
- What's wrong (Homebrew source):
  1. Several `uninstall`/`zap` directives run root commands through Homebrew's own sudo, and
     the JSON for them has **no** `sudo` field: `abstract_uninstall.rb` `uninstall_delete`
     (`xargs … /bin/rm -r -f` with `sudo: true`, :687-706), `uninstall_kext` (:603-640),
     `uninstall_pkgutil` (:676), `uninstall_launchctl` (system domain, `sudo_as_root`,
     :277-345), and `rmdir`/`trash` (`/bin/ls` with sudo, :756). `to_h` is just
     `directives.to_h` (:115), so a template edit such as `uninstall delete: "/Library/…"`,
     `zap pkgutil: "…"`, or changing the existing `launchctl: "@BUNDLE_ID@.helper"` to another
     service passes: `uninstall` and `zap` are allowed keys, and the walk only looks for
     `"sudo": true`. K9 calls this "a directive that a **future** Homebrew adds", but these
     directives exist today in 7.0.19. The existing `launchctl:` is itself a root action that
     the stated allow-list doesn't list.
  2. `brew info --json=v2` uses `to_hash_with_variations` (`cask.rb:693-745`). When the cask
     has `on_system` blocks (both goldens have `on_arm`/`on_intel`), an artifact that differs
     on another OS or arch appears only under `variations.<tag>.artifacts`. The check reads
     only `casks[0].artifacts`, so an `on_intel do preflight_steps … sudo: true end` (or
     `pkg`) is not seen on an arm runner.
  3. Minor: the uninstall `script` allow-list is a suffix match ("ends
     `/OpenConnect UI.app/Contents/Resources/helper/uninstall.sh`"), so a changed prefix passes.
- Fixed looks like: a closed **directive** list per artifact with pinned values:
  `uninstall` keys == {`launchctl`, `quit`, `script`}, where `launchctl` == `<bundle id>.helper`,
  `quit` == `<bundle id>`, and the `script` executable == the `app` artifact's `target` +
  `/Contents/Resources/helper/uninstall.sh` (exact);
  `zap` keys == {`script`, `trash`}, `zap script` has no `sudo`, and every `trash` path starts
  with `~/`. Any other directive refuses. The check walks `artifacts` and every
  `variations.*.artifacts` (the default branch refuses an unknown shape). Add T16 red rows for
  each shape below, fix G1's allow-list text, K9 and the Siblings row, and mark Self-review 1
  as fixed. Narrowing G1's invariant and listing these as known limits would also clear it, but
  a root `rm -rf` is a data-loss path, so the closed list is the better fix.
- Class: an allow-list keyed on a flag that only some root paths carry, read over one of
  several places the artifact can live.

| shape (template edit)                                                                            | result under the planned check    |
| ------------------------------------------------------------------------------------------------ | --------------------------------- |
| `uninstall delete: "/Library/Something"`                                                         | not caught (no `sudo` field)      |
| `zap pkgutil: "com.example.pkg"` / `uninstall kext: "x"`                                         | not caught                        |
| existing `launchctl:` changed to `"com.apple.something"`                                         | not caught                        |
| `uninstall rmdir: "/Library/X"`                                                                  | not caught                        |
| `on_intel do preflight_steps do run "/x", sudo: true end end` (arm runner)                       | not caught (only in `variations`) |
| `on_arm do pkg "x.pkg" end` on an intel runner                                                   | not caught                        |
| uninstall `script` executable `/tmp/a/OpenConnect UI.app/Contents/Resources/helper/uninstall.sh` | not caught (suffix match)         |
| top-level `preflight_steps` sudo `run`, `installer script: {sudo:true}`, `pkg`                   | caught (T16)                      |

## Checklist

| item                      | result                                                                               |
| ------------------------- | ------------------------------------------------------------------------------------ |
| 1 Threat model / refusals | G2 ok; G1 claim still broader than the check (F4)                                    |
| 2 Kinds                   | F4: uninstall/zap directive kinds and `variations` placement missing from G1's lists |
| 3 Locks                   | N/A — no lock                                                                        |
| 4 AC → test rows          | ok — T16/T17 added for F1; the r1 mapping is unchanged                               |
| 5 Known limits            | K9 mislabels existing directives as "future" (F4)                                    |
| 6 Siblings                | F4 (uninstall/zap root directives, OS/arch-gated stanzas)                            |
| 7 Doc fixes               | ok — D11 applied, D12 added (release.md cask row)                                    |
| 8 Outbound order          | N/A — no outbound call or job                                                        |
| 9 Stale text              | ok                                                                                   |

Self-review rows marked pass that fail: 1, 2, 6 (F4).

## Notes (non-blocking)

- N4 accept: the orchestrator's spec commit also re-padded the interface spec's Vocabulary and
  Amendments tables (prettier). The content is unchanged apart from A7 and the `helper` bullet.
- N5 accept: `stdout_path` is written by Homebrew's unprivileged parent, not by the sudo child
  (`install_steps.rb:1299-1304`), so the marker isn't a root write. G1 still needn't pin its
  value.
- N6 accept: §8b's allow-list line ("any other `sudo: true` command in postflight") is narrower
  than G1 but not false; T2 still holds it.

## Commands run

| command                                                                                                                         | exit |
| ------------------------------------------------------------------------------------------------------------------------------- | ---- |
| git fetch origin                                                                                                                | 0    |
| git rev-parse HEAD; git log --oneline origin/dev..HEAD; git diff --stat / diff origin/dev...HEAD -- docs/00-requirements        | 0    |
| grep/sed over /opt/homebrew/Library/Homebrew (cask/artifact/abstract_uninstall.rb, cask/cask.rb, install_steps.rb, cmd/info.rb) | 0    |
| grep/sed over packaging/homebrew/openconnect-ui.rb.in, .github/workflows/release.yml, scripts/tests/fixtures (fact check only)  | 0    |
