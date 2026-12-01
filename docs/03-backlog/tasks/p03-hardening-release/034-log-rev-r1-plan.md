verdict: FAIL
mode: plan
pass_sha: 649494a

# 034 — plan review, round 1

Scope: `034-log-plan.md` at 649494a, the task doc, spec_refs (interface spec v1 §Users and scope,
§F18, §Packaging, A2; tech spec v01 line 44), register rows NFR-PLAT-001 / FR-UPD-001 and its
_When a requirement changes_ rules, ADR 0013, `general.md` _Claims and guards_. Plan mode: no code,
tests, `make` or probes; full gate not run, by policy. Two plan claims checked read-only: Homebrew's
`depends_on macos` with a bare symbol means `>=` (`/opt/homebrew/Library/Homebrew/cask/dsl/depends_on.rb:100`),
so `:sonoma` is right; `check.yml` has no `secrets` / token / write permission, so G2's sibling rule
fits it.

## Checklist

| item | result |
| --- | --- |
| 1 Threat model and refusal shapes | pass (G1–G7 each: invariant, threat line, allow-list, refusing default with exit code and text; §8b shapes mapped to G1/G2) |
| 2 Kinds | FAIL: F3 (workflow file extensions) |
| 3 Locks | N/A — no lock; the serialisation is the `homebrew-tap` concurrency group plus git's ref update (overlap test row) |
| 4 AC → test row | pass (AC 1–9, §8, §8b, §9b, §13 each have a row; AC 4/7 are CI-only on the first tag, with the refusal unit row) |
| 5 Known limits | FAIL: F2 (re-run), F5 (kill switch on `brew upgrade`) |
| 6 Siblings | pass, apart from F3's unlisted sibling (a `.yaml` workflow) |
| 7 Doc fixes | FAIL: F1 (spec / register path), F4 (task doc sites missing) |
| 8 Outbound order | FAIL: F2 |
| 9 Stale text | pass |

Self-review rows that fail: item 7 (pass → F1, F4: the `grep 'macOS 13'` missed `:ventura`, and D16
has no text), item 5 (pass → F2, F5), item 2 (pass → F3), item 8 (pass → F2).

## Findings (most severe first)

### F1 — Minimum macOS above 13: the register row is changed with no spec source; the spec amendment has no text (needs a human decision)

- Where: plan _Doc fixes_ D15 (register `requirements.md:106` + change log), D16 (interface spec
  `openconnect-ui-requirements-v1.md:9`, tech spec `openconnect-ui-technical-specification-v01.md:44`), D8 (README).
- What's wrong: the register's rules (`requirements.md` _When a requirement changes_ step 1, and
  `create-task` _Requirement change path_ step 1) say the spec changes first (an amendment `A<n>` row
  plus an "Amended" note) and "never edit a row without that source"; "the spec wins". D15 rewrites
  NFR-PLAT-001 to "macOS 14+ / 15+" and cites "task 034 §2 (developer decision)" as the source, while
  D16 leaves both specs saying "macOS 13+" with only "needs a spec amendment". After the PR the
  register and the spec disagree, and by the register's own rule the row is the one that's wrong.
  The task doc's §2 says "through the register's change path": that path starts with the spec change
  and showing it to the user. Also D15 and D8 write 14 / 15 as fact, while Known limit 3 says the
  values are unknown until the first tag builds: a claim with nothing to back it.
- Human decision needed: yes. §2 already decided "never lower than what they need", so going above
  13 is decided in principle. What still needs a human is approving the amendment text for the
  locked interface spec (§Users and scope) and the tech spec (line 44), since agents don't amend a
  locked spec without the user seeing it. The developer may also want to look at the option the
  plan doesn't weigh: building the openconnect tree from source with `MACOSX_DEPLOYMENT_TARGET=13.0`
  to keep 13+. That costs CI time and makes the build more fragile.
- Fixed looks like: D16 becomes an exact row marked _human approval_. Interface spec _Amendments to
  v1_ gets a new row: `| A4 | 2026-12-01 | Minimum macOS follows the bundled openconnect: the release app's minimum is the highest minos of its bundled openconnect tree (at least 13); the cask states it per architecture | Homebrew bottles of openconnect's dependencies exist only for macOS 14+ (Apple Silicon) and are built from source on the oldest Intel runner (task 034 P1) | §Users and scope |`.
  Line 9 changes from "Single user on their own Mac (Apple Silicon and Intel, macOS 13+)." to "Single
  user on their own Mac (Apple Silicon and Intel; macOS 13+ for the app's own binaries, and the
  release's minimum is that of its bundled openconnect, stated in the cask) _(Amended A4, 2026-12-01)_."
  Tech spec line 44 gets the same text through its own amendment row. D15 is applied only after A4
  and cites `spec A4` as its source: "Runs on macOS 13+ (the Rust binaries); a release's minimum is
  the highest minos of its bundled openconnect (cask `depends_on macos`, per architecture), Apple
  Silicon and Intel; single user on their own Mac". D8 drops the fixed "14 / 15" or marks it
  "expected; set by the first release build (Known limit 3)".
- Class: a requirement change made without its source. Sibling table:

| shape | result |
| --- | --- |
| register row edited (D15) | no spec source: finding |
| interface spec §Users and scope (D16) | no text: finding |
| tech spec line 44 (D16) | no text: finding |
| task doc §5 / §14 "macOS 13+" | not in Doc fixes: F4 |
| README D8 states 14 / 15 as fact | contradicts Known limit 3: finding |
| ADR 0013 | says nothing about a minimum: no change needed |

### F2 — Re-running a published tag replaces the zips under a live cask, and their hashes change

- Where: plan `publish` (`gh release upload … --clobber`), §8 re-run row, T7, _Outbound order_,
  Known limit 5.
- What's wrong: rebuilt ad-hoc zips aren't byte-identical (ditto timestamps, a fresh build), so a
  re-run's `--clobber` gives the current version's assets new SHA-256 values. The tap's cask for that
  version keeps the old hashes until `tap` runs, which comes after `install-test` (up to 45 min).
  During that time `brew install` / `brew upgrade` fail Homebrew's checksum check. If `install-test`
  fails, or G7 skips `tap`, the hashes stay wrong. Re-running an older tag (T7) replaces that older
  release's assets, and no cask is ever updated to match them. No row or Known limit covers this, and
  the _Outbound order_ table has no outcome for "release already holds assets".
- Fixed looks like: either (a) `publish` with the release already holding all 3 assets refuses to
  clobber (exit 1 `release vX.Y.Z already published; delete it to rebuild`), uploads only missing
  assets, and a test row in `release-publish.test.mjs` proves it; or (b) a Known limit plus a
  `docs/release.md` step: "re-running a published tag breaks installs until `tap` finishes; delete
  the release and the cask commit first". With (a), §8's "release is updated" needs a Doc fixes row.
- Class: an outbound write that changes data another published artifact pins. Sibling table:

| shape | result |
| --- | --- |
| re-run of the newest tag, install-test passes | wrong hashes for up to 45 min: finding |
| re-run of the newest tag, install-test fails | cask's hashes stay wrong: finding |
| re-run of an older tag (G7 skips tap) | older release's hashes no longer match anything published: finding |
| first run (no release) | fine |
| re-run after `publish` failed before uploading | fine (no live cask points at it) |

### F3 — Workflow lint covers `*.yml` only; GitHub also runs `.yaml` workflows

- Where: plan `verify` ("`workflow-lint.mjs` on every `.github/workflows/*.yml`"), G2's allow-list,
  _Siblings_ row `check.yml`.
- What's wrong: GitHub Actions runs `.github/workflows/*.yml` and `*.yaml`. A
  `.github/workflows/x.yaml` with `pull_request_target` and `secrets.TAP_TOKEN` is never linted. That
  is exactly §8b's threat, and the default branch passes it, against `general.md` _Guards_ rule 5.
  The kinds list (file names in the workflows dir) isn't closed.
- Fixed looks like: the lint lists `.github/workflows/` itself. `*.yml` and `*.yaml` are both
  parsed. Any other entry (another extension, a subdirectory, a symlink) gets exit 1
  `workflow-lint: <name>: not a known workflow file`. Add test rows in `release-workflow.test.mjs`
  for a `.yaml` copy with `pull_request_target` (refused) and for a test-defined `ocui-test.yml.bak`
  (refused).
- Class: the guard's input set is open. Sibling table:

| shape | result |
| --- | --- |
| `release.yml` | linted |
| `check.yml` | linted |
| `evil.yaml` | not linted: finding |
| `.github/workflows/sub/x.yml` | not covered by the plan: say what it gets |
| symlinked `.yml` | not covered by the plan: say what it gets |

### F4 — [wording] Task doc sites still say macOS 13 / Ventura / token value

- `034-…md:41`: old "The cask: `depends_on macos: \">= :ventura\"`;" → new "The cask: `depends_on macos:` the app's `LSMinimumSystemVersion` per architecture (`render-cask.mjs` closed table, e.g. `:sonoma`);"
- `034-…md:99`: old "- NFR-PLAT-001 — release part: an Apple Silicon and an Intel app, macOS 13+." → new "- NFR-PLAT-001 — release part: an Apple Silicon and an Intel app; minimum macOS = the bundled openconnect's highest minos (spec A4)."
- `034-…md:195`: old "- §Users and scope / NFR-PLAT-001: macOS 13+, Apple Silicon and Intel." → new "- §Users and scope / NFR-PLAT-001 (amended A4): macOS 13+ for the app's binaries; the release's minimum follows the bundled openconnect; Apple Silicon and Intel."
- `034-…md` §13 AC 6 line: old "logs scanned for the token value in CI." → new "logs and artifacts scanned for GitHub token shapes (`github_pat_`, `ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`) in CI (the scan job has no access to the token's value)."
- Add these as rows D18–D21 (_orchestrator_). Lines 99 and 195 depend on F1's A4.

### F5 — [wording] Known limit 4 doesn't say `brew upgrade` removes the kill switch's pf rules

- Code isn't affected. Under P3, `brew upgrade` runs the uninstall script, and by §2 that removes
  "the kill-switch pf anchor and state file". Until the upgraded app reinstalls the Helper,
  traffic is not blocked outside the Tunnel. That's a real effect on a security feature, and the
  limit doesn't state it.
- Plan Known limit 4 (and its D2 copy in §8, plus README D9's upgrade text): old "a Tunnel up
  during `brew upgrade` stops." → new "a Tunnel up during `brew upgrade` stops, and the kill switch's
  pf rules and state file are removed, so traffic is not blocked until the upgraded app reinstalls
  the Helper and the user turns the kill switch on again (or the Agent re-applies it on its next
  Connect)."

## Notes (non-blocking)

- accept: G6 relies on sudo's `env_delete` to strip `BASH_ENV` / `SHELLOPTS` before
  `uninstall.sh`'s own bash starts, because `env -i` clears only the environment of
  `helper-install.sh`. Worth one sentence in G6's "doesn't" column (guard).
- accept: AC 4 / AC 7 / AC 1–3 CI rows first run on the developer's first tag (agents never push
  tags). Their local script tests stand in until then.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git log --oneline -3` | 0 |
| `grep -rn "macOS 13\|ventura\|Ventura\|13+" docs README.md packaging Makefile` | 0 |
| `grep -n "secrets\|token\|permissions\|write\|uses:" .github/workflows/check.yml` | 0 |
| `grep -n "def macos=" -A30 /opt/homebrew/Library/Homebrew/cask/dsl/depends_on.rb` | 0 |
