verdict: FAIL
mode: scoped
pass_sha: c1e1b59

# 031: review, round 4 (scoped)

run: quick · branch `task/031-bundle-openconnect-and-its-libraries-in-the-signed-app-verified-before-use` at c1e1b59 · base `origin/dev` · previous review 92b0e43 (031-log-rev-r3.md)

Full gate not run, by policy. Not run: preflight, test baseline, test-related (run level quick). Scope: the path-guard class (r1 F1 → r2 F1 → r3 F1) under human ruling A, the 2777 rows of `packaging/bundled-paths.txt`, `.gitleaks.toml`, the `nosemgrep` on `cli.rs parse_checked`, and the task doc rows applied in c1e1b59.

Not reviewed: anything outside that scope. That includes the rest of the task as reviewed in r2 and r3, T83 `make release-adhoc` (not rerun; `check_paths` on the shipped tree was run instead), T71, and the r3 N1 tunnel tests.

Both findings are `[wording]`. The code and tests are right. No probe got a user-writable path past G9.

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## Tests run (new / changed by the round)

| command                                                                                                                                                                                                                    | result                    |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| `make x CMD="cargo build --workspace --all-targets"`                                                                                                                                                                       | 0                         |
| `cargo nextest run -p helper --test openconnect_bundle --run-ignored all -E 'test(bundled_paths_rows_and_tokens) \| test(bundle_openconnect_compiled_in_paths) \| test(bundled_paths_rows_are_justified)'` (T74, T72, T84) | 3/3 pass                  |
| `cargo nextest run -p agent --test release_check -E 'test(check_release_item_15)'` (T82, volfs row)                                                                                                                        | 1/1 pass (31.7 s)         |
| `make security`                                                                                                                                                                                                            | 0 (`all scanners passed`) |
| 4.2 test-related                                                                                                                                                                                                           | not run (run: quick)      |

## Scope checks

| #   | check                                            | result                                                                                                                                                                                                                                                                                                                                                |
| --- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | r3 F1 `/.vol` shapes refused, red before the fix | old `lib.sh` (92b0e43) exits 0 for the cstring `module: /.vol/16777233/130372979`, the const `x=/.vol/1/2` and `__TEXT,__text` `/.vol/1/2`. The new `lib.sh` exits 1 for each. T74, T72 and T82 rows are present and pass. The r2 shapes (unchanged T72, T74, T60b and T61 rows) pass.                                                                |
| 2   | default refuses unnamed paths                    | `/ocui-unnamed-rev/x` in a cstring and in `__TEXT,__text` → 1. A `<unreadable slice>` line goes to `none` → refused.                                                                                                                                                                                                                                  |
| 3   | rows                                             | See _Rows_ below. No round-4 row lets a user-writable path through.                                                                                                                                                                                                                                                                                   |
| 4   | `.gitleaks.toml`, `nosemgrep`                    | The regex is anchored at both ends. It names three 16-char prefixes, and each matches one P6 row of libgnutls' `__TEXT,__const` (each found once in the shipped `libgnutls.30.dylib`, next to gnutls' self-test keys). `try_parse_checked_from` passes argv to clap, which uses argv[0] only as the program name. `make security` 0. Notes N3 and N4. |
| 5   | task doc rows (c1e1b59) match the code           | §1, §2 and §8b match `path_strings` / `path_classify` / `check_paths` (and the probes). Two items are untrue: KL22 "(2776 rows)" (F1) and the KL18 "bytes after a run that passes" (F2).                                                                                                                                                              |

### Rows (`packaging/bundled-paths.txt`, 2777 rows: 2769 keep, 8 patch; 56 at 92b0e43)

- **P6 (2623 rows):** T84 passes. An independent scan checked every P6 row: for each `/`, every suffix of the text before it and the whole component after it, case-insensitive, against `ls -a /` and a list of root entries other Macs have (`nix`, `sw`, `net`, `Network`, `mnt`, `.vol`, `.file`, …). The only hits are `.` / `..` (they resolve to `/`, and the next component is checked) and libunistring `SW/` / `Sw/` (table bytes; `/sw` is root-owned Fink on Macs that have it, and absent here). So no P6 row names a user-writable location.
- **P7 (98 rows):** read them all. They are printf / URL / XML formats (`%s/%s` ×3 are run-time paths, in KL18), `__FILE__` names (`../x509/common.h` → `/x509/…`, absent; `system/*.c` → `/System/…`, sealed), `/dev/crypto` messages and table runs. None is a user-writable path.
- **User-writable keep rows:** `/tmp` and `/var/tmp` (libopenconnect, CSD only), `<brew>/etc/gnutls/cert.pem`, `<brew>/etc/gnutls/config` and the `<brew>/Cellar/*/<v>/share/locale` rows (KL 8, 9, 15). All are from before round 4 and unchanged this round. The probes confirm each passes only as the exact whole run and only in its own file.
- **"Explicit keep row with a reason":** each P6 row is a literal string in its own row with a non-empty reason, so it matches the ruling's wording. But the reason is a generated class tag (`P6 <sections>`), not a reason written and reviewed per row. What makes these rows safe is T84's mechanical P6 claim on the build Mac, not a human reading each row. In substance this is option B's check frozen into a literal list. It is stronger than option B because it fails closed on any new run. Whether a class tag counts as "a reason" is for the human to decide (031-log-imp-r4.md _Notes_, option B). I do not count it as a finding.

## Findings

### F1 [wording] KL22 says "2776 rows"; the file has 2777 rows (task doc line 168)

- Where: `031-bundle-openconnect-…-verified-before-use.md:168` (and the impl log and plan, which are append-only).
- How found: `grep -vc '^#' packaging/bundled-paths.txt` gives 2777. That is 56 rows at 92b0e43 plus 2721 new (2623 P6 + 98 P7). The plan's "55" is the number of rows matched at 6af881e, not the number of rows in the file. The P5+P6+P7 keep rows alone are fewer than 2776.
- Fix: `…-verified-before-use.md:168`: `Fix Round 4 P6 / P7 (2776 rows)` → `Fix Round 4 P6 / P7 (2623 and 98 rows; the file has 2777)`.
- Class: doc number against the code. Siblings: P6 = 2623 (true), P7 = 98 (true), T84 doc "four fields" (true), threat-model has no count, app.md has no count.

### F2 [wording] KL18 says "the bytes after" a passing run are not seen; G9 does see them when they hold a `/` (threat-model.md:55, task doc line 164)

- How found: a const `"/var/tmp\x01/x"` in `libopenconnect.5.dylib`, checked against the real list, gives exit 1 `compiled-in path /x is not in bundled-paths.txt`. `"/System/ocui-none\x01/tmp"` gives exit 1 (`/tmp`). `"/usr/lib/x\x01/../../tmp/x"` gives exit 1. What G9 misses is a continuation that holds no `/` (`/tmp\x01evil`). The claim overstates the gap. The code is right.
- Fix:
  - `docs/01-technical-specs/05-security/threat-model.md:55`: `and the bytes after a non-printable byte that ends a passing run are` → `and bytes holding no `/` that continue a passing run past a non-printable byte (`/tmp\x01evil`) are`.
  - `…-verified-before-use.md:164`: `the bytes after a run that passes (`/tmp\x01evil`passes by libopenconnect's`/tmp` row)` → `bytes holding no `/` after a run that passes (`/tmp\x01evil`passes by libopenconnect's`/tmp`row;`/tmp\x01/x` is refused)`.
- Class: an absolute limit claim that a probe breaks. Sibling table:

| shape                                      | result            |
| ------------------------------------------ | ----------------- |
| `/var/tmp\x01/x` (libopenconnect)          | 1, `/x`           |
| `/System/ocui-none\x01/tmp`                | 1, `/tmp`         |
| `/usr/lib/x\x01/../../tmp/x`               | 1, `/../../tmp/x` |
| `/\x80tmp\x80/x` (libopenconnect, `/` row) | 1, `/x`           |
| `\x01/.vol/1/2`                            | 1, `/.vol/1/2`    |

## Probes (new; all with `packaging/lib.sh` at c1e1b59 unless marked)

| probe                                                                                                                    | list  | result                                         |
| ------------------------------------------------------------------------------------------------------------------------ | ----- | ---------------------------------------------- |
| old lib.sh: cstring `module: /.vol/16777233/130372979` / const `x=/.vol/1/2` / text `/.vol/1/2`                          | empty | 0 / 0 / 0 (red)                                |
| same three shapes, new lib.sh                                                                                            | empty | 1 / 1 / 1                                      |
| `\x01/.vol/1/2` const                                                                                                    | empty | 1                                              |
| `/ocui-unnamed-rev/x` cstring / `__TEXT,__text` (old: 1 / 0)                                                             | empty | 1 / 1                                          |
| `/Users/Shared/x` in `__DATA,__data`                                                                                     | real  | 1                                              |
| `/private/tmp/x` in `__DATA_CONST,__ocui`                                                                                | real  | 1                                              |
| `/tmp/x` in custom segment `__OCUI,__x`                                                                                  | real  | 1                                              |
| `/tmp` in libx (row belongs to libopenconnect)                                                                           | real  | 1                                              |
| `/tmp` in libopenconnect / `/tmp/x` / `/Tmp/x`                                                                           | real  | 0 / 1 / 1                                      |
| `x/usr/lib/libz.1.dylib` (sealed mid-run)                                                                                | real  | 1                                              |
| `/usr/lib/../../tmp/x`                                                                                                   | real  | 1                                              |
| `/usr/lib/cron/x` (symlink to root-owned `/private/var/at`, accepted r3)                                                 | real  | 0                                              |
| relative `tmp/x`                                                                                                         | real  | 1                                              |
| P6 text `A/` in another file                                                                                             | real  | 1                                              |
| `~/.stokenrc` in libstoken                                                                                               | real  | 1                                              |
| `<brew>`: `/opt/homebrew/etc/gnutls/config` / `…config2`                                                                 | real  | 0 (KL9) / 1                                    |
| `<v>`: `…/Cellar/gnutls/../share/locale` / `…/gnutls/a/b/share/locale`                                                   | real  | 1 / 1                                          |
| `/.file/id=1.2`                                                                                                          | real  | 1                                              |
| `C:\tmp` (no `/`)                                                                                                        | real  | 0 (no `/`, KL18 "relative path without a `/`") |
| `check_paths target/release/openconnect-bundle packaging/bundled-paths.txt`                                              | real  | 0 (1.5 s)                                      |
| `p6_claim_fails` (copied from the test, compiled with rustc): `xtmp/evil`, `x.tmp/evil`, `-tmp/x` / `Users/x`, `a=tmp/x` | n/a   | None ×3 / Some ×2 (note N1)                    |
| scan of all P6 rows (suffixes before each `/`, component after it, against `/` entries plus other Macs' roots)           | real  | only `.`, `..`, `SW/` (note N2)                |

## Non-blocking notes

- N1 defer (task 031 next fix round, or a Bug task): `p6_claim_fails` checks only the whole `[A-Za-z0-9._+-]` word before a `/`, not its suffixes. A future P6 row such as `xtmp/evil` would pass T84, and a pointer into the middle of that run is the relative path `tmp/evil`, which resolves to `/tmp/evil` from cwd `/`. No current row has this shape (scan above). Fix: check every suffix of the word, allowing `.` and `..` (flag: guard).
- N2 accept: the P6 claim is checked only on the build Mac. Two libunistring table runs (`SW/`, `Sw/`) would fail T84 on a Mac with Fink's `/sw`, which is root-owned. check-release does not re-evaluate the claim on the build Mac. That is by design (KL22).
- N3 accept: the `.gitleaks.toml` regex is a global allow-list, not scoped to `packaging/bundled-paths.txt`. A real key would have to share 16 base64 characters (about 36 bits of key material) to be hidden. Scoping it by path is optional (flag: secret).
- N4 accept: `nosemgrep args-os` on `cli.rs:196`. `try_parse_checked_from` hands argv to clap, and clap is not multicall, so argv[0] is only the program name in messages.

## Commands run

| command                                                                                                                                                                                                                 | exit            |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| `git fetch origin`; `git pull`; `git log`; `git diff --stat 92b0e43 HEAD`; `git diff 92b0e43 HEAD -- packaging/lib.sh crates/… .gitleaks.toml docs/01-technical-specs packaging/*.sh`; `git show c1e1b59 -- <task doc>` | 0               |
| `node scripts/test-evidence.mjs check --app app --task-doc <031 doc>`                                                                                                                                                   | 1 (`reuse: no`) |
| `make tools-up`; `make x CMD="cargo build --workspace --all-targets"`                                                                                                                                                   | 0; 0            |
| `make x CMD="cargo nextest run -p helper --test openconnect_bundle --run-ignored all -j 4 -E '…T72, T74, T84…'"`                                                                                                        | 0 (3/3)         |
| `make x CMD="cargo nextest run -p agent --test release_check -E 'test(check_release_item_15)'"`                                                                                                                         | 0 (1/1)         |
| `/tmp/rev031r4/probe.sh` (cc a test-defined dylib + `check_paths`), old and new `lib.sh`, 29 shapes                                                                                                                     | as tables       |
| `check_paths` on `target/release/openconnect-bundle`                                                                                                                                                                    | 0               |
| `python3 -I scan.py`, `scan2.py` (P6 row scans)                                                                                                                                                                         | 0               |
| `rustc p6.rs` (copied `p6_claim_fails`) and run                                                                                                                                                                         | 0               |
| `make security`                                                                                                                                                                                                         | 0               |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                          | 0               |
| `grep` / `wc` row counts, gitleaks key prefixes in the shipped libgnutls                                                                                                                                                | 0               |
