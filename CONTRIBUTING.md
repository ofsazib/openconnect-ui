# Contributing to OpenConnect UI

Thanks for helping. This file covers setting up, the branch and commit rules, the gate a change
must pass, and how to report a bug. Everyone taking part follows the
[Code of Conduct](CODE_OF_CONDUCT.md).

## Set up

You need a Mac with macOS 13 or later, the Xcode command-line tools, [Homebrew](https://brew.sh),
[rustup](https://rustup.rs), Node 20 or later and git. Then:

```sh
git clone https://github.com/ofsazib/openconnect-ui.git
cd openconnect-ui
git switch dev
make host-tools     # the pinned Rust toolchain and tools (tools.versions), then the security databases
make check          # must pass before you start
```

The full list of host tools, and the development, Helper and release targets, is in
[docs/user-guide.md](docs/user-guide.md) (_Development and release reference_).

## Branches and commits

- Work on a branch `task/<id>-<slug>` cut from `dev`. Open the pull request against `dev`. The
  maintainer merges `dev` into `main` for a release.
- Commits follow [Conventional Commits](https://www.conventionalcommits.org/) with the task id:
  `feat(agent): add the reconnect banner (task 052)`. Types: `feat`, `fix`, `refactor`, `test`,
  `docs`, `chore`, `build`, `ci`. One logical change per commit.
- Never commit a secret, a `.env` file, a real VPN host or a personal email address.

## Task docs

Work is planned as Markdown task docs under `docs/03-backlog/tasks/` (open tasks in
`docs/03-backlog/tasks/<phase>/`), grouped into epics in
[docs/03-backlog/roadmap.md](docs/03-backlog/roadmap.md). A pull request names its task id. For a
larger change, open an issue first so it can get a task doc.

## The gate

`make check` runs the format check, clippy, `cargo check` (also for `x86_64-apple-darwin`), the
tests with coverage (80 % of lines), the Helper import check and `make security` (gitleaks,
cargo audit, cargo deny, osv-scanner, semgrep). It must pass before every push. Tests come first:
every acceptance criterion and every line of the task doc's Section 13 gets a test.

One test depends on how your Mac is set up: `runtime_signed_copy_needs_library_validation_off`
checks that dyld refuses the bundled openconnect's dylibs without the
`disable-library-validation` entitlement. It does that only where a small probe shows that dyld
enforces library validation (a Mac with the default security settings). Where it doesn't, as on
GitHub's macOS runners, it prints a note and checks only the entitled copy.

Before you write code, read:

- the non-negotiable invariants in [AGENTS.md](AGENTS.md) (deny by default, validate at the
  boundary, no personal data in logs, no secrets in code, secrets only in the Keychain, the
  Helper's fixed command set);
- [docs/01-technical-specs/07-coding-standards/general.md](docs/01-technical-specs/07-coding-standards/general.md)
  (also the test checklist) and
  [docs/01-technical-specs/07-coding-standards/app.md](docs/01-technical-specs/07-coding-standards/app.md);
- the architecture in [docs/01-technical-specs/](docs/01-technical-specs/).

## Coverage in CI

The `coverage` job of `.github/workflows/check.yml` runs on pull requests and pushes to `dev`
(never on a push to `main`: `main` is covered by the `dev` → `main` pull request's run, and the
CI and coverage badges show `dev`). It runs the suite under cargo llvm-cov and
uploads the lcov report to Codecov without a token. A failed upload does not fail the job
(`fail_ci_if_error: false`), and the job is separate from the `app` job that runs `make check`,
which doesn't depend on it; a failing test still fails it. Both jobs (task 049) install
cargo-nextest and cargo-llvm-cov (and `app` also cargo-audit and cargo-deny) as prebuilt binaries
at the `tools.versions` pins (`scripts/ci-tools.mjs`, `taiki-e/install-action`, no fallback),
restore the Rust build cache that pushes to `dev` save, and stop after 60 minutes. The job merges the coverage profiles with
`--failure-mode all` and then `scripts/coverage-merge-check.mjs` checks the result: one partial
profile (a file whose header is corrupt, left by a process killed while it wrote it) is skipped
and named in the log; a second one, any other unreadable profile, any other `warning:` or `error:`
line of the merge, or an empty lcov report fails the job. The badge is a
lower bound of what is tested: `platform/` (the macOS adapters) and `main.rs` are left out of the
count, as in `make check`; doctests are not counted; the privileged Helper end-to-end test
(`make it`) and paths that need a real menu bar do not run in CI. Uploads from `dev` and
branches of this repository are accepted only while the Codecov setting Global Upload Token is
"Not required"; otherwise only uploads from forks land and the badge shows unknown.

## Generated files

- `THIRD_PARTY_NOTICES.md`: after adding, removing or updating a Rust dependency, run
  `node scripts/third-party-notices.mjs`; `make test` fails while the file is stale.
- The README screenshots in `docs/assets/` are rendered from the real view code with a demo
  Profile, not captured from the screen (no window shadow or menu-bar context). After a change to
  the popover or Settings, render them again and commit the PNGs:

  ```sh
  OCUI_WRITE_SCREENSHOTS=1 cargo nextest run -p agent --all-features --run-ignored only -E 'test(write_readme_screenshots)'
  ```

## Reporting a bug

Open an issue with the _Bug report_ form: the app version, macOS version, Mac, how you installed
it, the steps, and a log excerpt. Replace real server hosts and usernames with placeholders
(`vpn.example.com`, `demo`), and never paste a password, one-time code or Session cookie. Report
security issues privately as [SECURITY.md](SECURITY.md) says.
