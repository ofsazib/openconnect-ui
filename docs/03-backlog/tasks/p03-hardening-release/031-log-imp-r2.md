# 031 — implementation log, round 2

run: quick · mode: fix · size: full · approach: change · inputs: 031-log-rev-r1.md, 031-log-rev-r1-sec.md, human ruling (p11-kit), plan _Fix Round 2_

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `git pull --ff-only` | 0 | a89478d |
| probes R1–R8 (plan _Fix Round 2_): `otool -l` / `-v -s`, section scan, in-place patch of a copy, `DYLD_PRINT_LIBRARIES`, planted module, `/usr/bin/openssl s_server` TLS, each protocol | 0 | a89478d (+ /tmp copies) |
| `bash -n packaging/{lib.sh,bundle-openconnect.sh,check-release.sh,vpnc-wrapper.sh}` | 0 | 65d574d |
| `make x CMD="cargo fmt --all --check && cargo clippy -p helper -p agent --all-targets --all-features --locked -- -D warnings"` | 0 | 65d574d |
| `make x CMD="cargo nextest run -p helper --test openconnect_bundle --test install_script --test signature --test vpnc_wrapper --run-ignored all --no-fail-fast && cargo nextest run -p agent --test release_check --no-fail-fast"` | 2 (helper: 62/62 pass incl. T71; release_check: 29/30, `check_release_item_15` TIMEOUT at 120 s with host load 35–55 from another worktree's semgrep) | 65d574d |
| `make x CMD="cargo nextest run -p agent --test release_check --no-fail-fast"` (rerun) | 2 (28/30; `check_release_item_15`, `check_release_refuses_a_release_helper_without_a_matching_team_id` TIMEOUT, load 55) | 4ad4dc1 |
| `make x CMD="cargo nextest run -p agent --test release_check -j 1 check_release_item_15 check_release_refuses_a_release_helper_without_a_matching_team_id"` | 0 (23 s, 20 s) | 4ad4dc1 |
| red check T71: `bundled-paths.txt` `patch` → `keep` (restored after) | T71 fails: `--version: loaded /opt/homebrew/Cellar/p11-kit/0.26.6/lib/pkcs11/p11-kit-trust.dylib` | 7c7d4d0 + uncommitted |
| T83 `make release-adhoc` | 0; `check-release: ok` twice (app, DMG), warnings only (archs, minos 26.0, H1 a); release copy's `libp11-kit` holds no `<brew>/etc/pkcs11` string | 65d574d |
| `make security` | 2: gitleaks (commits) KF-017 only (2542320, 412255a; `git merge-base --is-ancestor` → 1 for both); working tree, cargo audit/deny, osv-scanner, semgrep pass | 4ad4dc1 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 `continue` | 65d574d |
| `node scripts/claims-scan.mjs` | 0 | 4ad4dc1 |

Files edited: `packaging/lib.sh`, `packaging/bundle-openconnect.sh`, `packaging/check-release.sh`, `packaging/bundled-paths.txt` (new), `packaging/bundled-imports.txt`, `packaging/openconnect.entitlements`, `packaging/third-party-header.md`, `packaging/vpnc-wrapper.sh` (header), `crates/helper/tests/openconnect_bundle.rs`, `crates/agent/tests/release_check.rs`, `README.md`, `threat-model.md`, `app.md`, ADR 0014, ADR 0015, `.gitleaks.toml`, `031-log-plan.md`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| shellcheck / shfmt | not installed on this host and not part of `make check`; `bash -n` only |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F1 p11-kit module dirs | compiled-in absolute path naming code outside the copy | every path string of all 14 bundled Mach-Os, every data section (R1, R2): p11-kit 6 paths, gnutls `/etc/gnutls/pkcs11.conf` (code-loading `load=` config), openconnect default vpnc-script (in `__TEXT,__const`, missed by a cstring-only scan), the rest data / devices / SIP programs / non-paths | patched (T73, T71); closed list G9 at bundle time and check-release (T72, T74, T82 ×3) |
| F1 test masked by sandbox | AC5 test hides loads | T70 (fixture; no Homebrew in it), T71 | T71 rewritten without sandbox, planted modules + control run; red check above |
| F1 doc claims | sentence wider than code | review "Where" list + `git grep -i 'p11-kit\|pkcs11\|unmodified\|libraries it loads\|pins the libraries'` + stale flat path `<id>.vpnc-wrapper` | all repo files fixed; task doc rows below (orchestrator) |
| gitleaks false positive | library file name read as a token | `gitleaks dir` on the plan: one string | `.gitleaks.toml` closed regex `^libtomcrypt\.1\.dylib$` |

## Notes

| item | detail |
| --- | --- |
| ruling choice | in-place overwrite with `/System/ocui-none` (sealed system volume: cannot be created, root included); p11-kit then reads no config and loads no module; no rebuild from source needed |
| guard default branch | `lib.sh check_paths` `else` arm → `… is not in bundled-paths.txt`; T72 row `/ocui-test-defined/never/listed`, T74 row kind `allow` |
| `keep` rows that are programs | `/bin/sh`, `/usr/bin/open`, `/usr/bin/ntlm_auth` (SIP-protected, already ruled in `bundled-imports.txt`) are `keep` rows although not data; the ruling named data-only entries: orchestrator may want a human nod |
| untested defensive branches | `file_path_strings` `<unreadable slice>` (no construct makes `lipo -archs` pass and `-thin` fail); `patch_paths` "bytes at offset differ" (re-read of what the scan just found; only a concurrent write) |
| timeouts | `release_check` 120 s timeouts only under host load 35–55 (another worktree's semgrep); both pass serially; not a race in the code (shell scripts run one per row) |
| KF-017 | still the only `make security` failure; not this diff |
| Known limits for task §8 | KL18 (G9 sees compiled-in strings only: runtime-built, UTF-16, single-component outside cstring, non-ASCII), KL19 (bundled p11-kit/gnutls/openconnect no longer byte-identical to Homebrew), KL20 (`/usr/local` bottles not probed) — text in plan _Fix Round 2_ |

Claims list (sentences this round added or changed):

| line | cleared by |
| --- | --- |
| `lib.sh` path_strings rules (a)(b)(c), sections skipped | T72 rows (cstring, `__TEXT,__const`, `__DATA,__data`, `~/`, contains brew, after newline, one-component cstring vs const) |
| `lib.sh` path_template_match `<brew>` 3 prefixes, `<v>` one component | T74 rows |
| `lib.sh` path_kind other kinds match nothing | T74 `allow`, comment row |
| `lib.sh` patch_paths overwrite / universal / shorter / no match unchanged | T73, T74 |
| `lib.sh` check_paths messages | T72, T74, T82 |
| `bundle-openconnect.sh:34-39` header | T72, T73 |
| `check-release.sh:31-32` item 15 | T82 rows (outside path, not neutralised, universal file) |
| `bundled-paths.txt` header and rows | T71 (real tree passes, `check-release: ok` in T83); R2/R3/R4/R8 probes for each `why` |
| `bundled-imports.txt` p11-kit rows | T71 (no module loaded with planted ones), T73 |
| `threat-model.md:47-56`, `:69` | T71 (`--version`, 7 protocol probes, password and cookie pinned TLS; images only copy / `/usr/lib/` / `/System/`; marker absent), G4/G5/G9 by construction |
| `app.md:39`, `:134-138` | file list; T72, T82 |
| `README.md:85-88` | T71; KL8/KL9 (data) |
| ADR 0014:16-19, ADR 0015:18-22, `openconnect.entitlements:8-11` | T60/T61 (graph), T66 (imports), T73 (patch) |
| `third-party-header.md:5-11`, `:23-24` | T73 (bundle step patches); install copies bytes as given (T41) |
| `vpnc-wrapper.sh:2-5` | T60 (bundled `etc/vpnc-wrapper` = this file), T11–T17 (copy check hashes it) |

Task doc rows (orchestrator-owned; exact old → new):

| where | old | new |
| --- | --- | --- |
| §1 last sentence | "Once installed, the root Helper runs openconnect only from files of the root-owned copy that match its manifest; the user-writable inputs left are Section 8 Known limits 7–9, 14 and 15." | "Once installed, the root Helper runs openconnect only from files of the root-owned copy that match its manifest, and that openconnect maps code only from the copy, `/usr/lib` and `/System`: the bundle step overwrites the compiled-in paths that name code outside it (p11-kit's config and module paths, gnutls' `pkcs11.conf`, the default vpnc-script) with `/System/ocui-none` and refuses any other compiled-in path outside `packaging/bundled-paths.txt`; the user-writable inputs left are data (Section 8 Known limits 8, 9, 15) and the install source (Known limit 14)." |
| §2 copy-step bullet end | "… outside `packaging/bundled-imports.txt` (Known limits 7, 16)." | "… outside `packaging/bundled-imports.txt` (Known limits 7, 16). It overwrites each compiled-in path string matching a `patch` row of `packaging/bundled-paths.txt` with `/System/ocui-none` and fails when any other compiled-in path string of a bundled Mach-O is outside `/usr/lib/`, `/System/` and that file's `keep` rows (round 2, human ruling; Known limit 18)." |
| §8 KL7 | "7. Runtime loads outside the manifest: `libp11-kit` may `dlopen` modules, or exec a `remote` command, named in `<brew>/etc/pkcs11/…` (user-writable); gnutls reaches p11-kit only for `pkcs11:` certificate URLs, which `args::build` never emits — checked by the Section 11 QA step, not by an automated test. The copy step's loader-symbol list is closed; a loader API outside it passes." | "7. PKCS#11 config: the bundled `libp11-kit`'s compiled-in config and module paths (`<brew>/etc/pkcs11.conf`, `<brew>/etc/pkcs11/modules`, `<brew>/etc/modules`, `<brew>/Cellar/p11-kit/<v>/lib/pkcs11`, `~/.config/pkcs11/…`) and gnutls' `/etc/gnutls/pkcs11.conf` are overwritten at bundle time with `/System/ocui-none`, so the root openconnect reads no PKCS#11 config and loads no module; proven on the build Mac by T71 (planted modules, `DYLD_PRINT_LIBRARIES`). The copy step's loader-symbol list is closed; a loader API outside it passes." |
| §8 KL16 last clause | "p11-kit's `remote` command comes from `<brew>/etc/pkcs11/…` config, reached only as in item 7." | "p11-kit's `remote` command would come from p11-kit config, which is no longer read (item 7)." |
| §8 new KL18–20 | — | KL18, KL19, KL20 as in plan _Fix Round 2_ → _Known limits (round 2)_ |
| §8b new bullet | — | "- a compiled-in path string of a bundled Mach-O outside `/usr/lib/`, `/System/` and its `keep` rows, or a `patch` string left in place (T72, T74, T82)." |
| §11 QA plant bullet | "… connect → no marker (Known limit 7)." | "… connect → no marker (Known limit 7; automated by T71)." |

## Final runs on merged HEAD (post 030.01 merge)

| command | exit | SHA |
|---|---|---|
| helper openconnect_bundle (incl. ignored T71), install_script, signature, vpnc_wrapper, -j 2 | 0 (62/62). First run at default parallelism: T71 failed at 38 s under host load 60; alone 9.5 s pass | 7e97572 |
| cargo nextest run -p helper --lib (cli + all unit tests) | 0 (209/209) after cargo build --workspace --all-targets; before it, 29+ fails: fake-openconnect older than its source (stale binary after merge, not a defect) | 7e97572 |
| cargo nextest run -p agent --test release_check | 2 (29/30; check_release_item_15 TIMEOUT 120 s at load 60); -j 1 check_release_item_15 passes (19.5 s) | 7e97572 |
| make security | 0, all scanners pass (KF-017 gone) | 7e97572 |
