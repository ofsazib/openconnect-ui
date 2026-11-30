verdict: FAIL
mode: security
pass_sha: 80e2f01cb3e706457f9215893800939beb08aad5

# 031 review, round 1, security pass

Full gate not run, by policy; scoped to the diff via test-related. run: quick: no test-related,
no baseline. Security pass: steps 1–2, 4b probes, checks h, i, k (4.1–4.2 and a–g are left to the
normal review).

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## Findings (most severe first)

### F1 (critical, security guard bypass): the root Helper's openconnect dlopens user-writable Homebrew code on every run (p11-kit modules), `--version` included

- Where: `packaging/bundled-imports.txt:10` (`libp11-kit.0.dylib _dlopen` row), task doc §8 Known
  limit 7, `docs/01-technical-specs/05-security/threat-model.md:48-50`, plan KL5. The bundled
  `lib/libp11-kit.0.dylib` has compiled-in config paths `/opt/homebrew/etc/pkcs11/modules`,
  `/opt/homebrew/etc/pkcs11.conf` and module dir `/opt/homebrew/Cellar/p11-kit/0.26.6/lib/pkcs11`,
  all owned by the user.
- What is wrong: the claim "gnutls reaches p11-kit only for `pkcs11:` certificate URLs, which
  `args::build` never emits" is false. Run with the Helper's exact environment
  (`env -i PATH=/usr/bin:/bin`, the `run_version` env), the bundled openconnect loads the
  p11-kit modules at start-up: `openconnect --version` (which `verify()` runs as root before every
  Connect and fingerprint probe) already dlopens
  `/opt/homebrew/Cellar/p11-kit/0.26.6/lib/pkcs11/p11-kit-trust.dylib` (user-owned, 0444, in a
  user-owned dir) and through it `/opt/homebrew/Cellar/libtasn1/4.21.0/lib/libtasn1.6.dylib`. A
  module file planted by the user in `/opt/homebrew/etc/pkcs11/modules/` runs its constructor.
  So a process running as the user gets code run as root: exactly the §8b threat line, and §1's
  "the root Helper runs openconnect only from files of the root-owned copy that match its
  manifest" does not hold. The hash check passes (the copy is intact); the code comes from outside it.
- How reproduced (bundle tree at `target/release/openconnect-bundle`, byte-identical to the
  installed copy, compiled-in paths are the same; run as the user, the root Helper runs the same
  argv/env as root):
  ```sh
  cd /tmp/rev031 && printf '#include <stdio.h>\n#include <unistd.h>\n__attribute__((constructor)) static void c(void){FILE*f=fopen("/tmp/rev031/MARKER","w");if(f){fprintf(f,"uid=%%d\\n",getuid());fclose(f);}}\n' > evil.c
  cc -dynamiclib -o evil.dylib evil.c
  printf 'module: /tmp/rev031/evil.dylib\n' > /opt/homebrew/etc/pkcs11/modules/zz-rev031.module
  env -i PATH=/usr/bin:/bin target/release/openconnect-bundle/bin/openconnect --version
  cat MARKER   # -> uid=501 : the planted constructor ran
  rm /opt/homebrew/etc/pkcs11/modules/zz-rev031.module
  env -i PATH=/usr/bin:/bin DYLD_PRINT_LIBRARIES=1 target/release/openconnect-bundle/bin/openconnect --version 2>&1 | grep homebrew
  # -> .../Cellar/p11-kit/0.26.6/lib/pkcs11/p11-kit-trust.dylib, .../Cellar/libtasn1/4.21.0/lib/libtasn1.6.dylib
  ```
  needs permanent test: with a test-defined p11-kit config dir and module (or the real compiled-in
  paths faked under a hidden prefix), the copied openconnect's `--version` and a Connect argv
  (both protocols' shapes) load no module and no file outside the copy (e.g. a constructor
  marker stays absent; `DYLD_PRINT_LIBRARIES` lists only the copy and `/usr/lib`, `/System`).
- Why the tests missed it: AC5's `installed_copy_runs_without_homebrew` and
  `real_homebrew_openconnect_runs_hidden` hide Homebrew, so the module dir is absent and nothing
  loads; the D9 import guard allow-lists `_dlopen` on the strength of the false claim; KL7 is
  "checked by the Section 11 QA step, not by an automated test".
- What "fixed" looks like: the root openconnect cannot load any PKCS#11 module or read any
  p11-kit config outside the root-owned copy (for example: rewrite or neutralise the compiled-in
  p11-kit config / module paths in the bundled `libp11-kit` to a root-owned location in the copy
  with an empty config, or ship without p11-kit loading if openconnect/gnutls allow it), proven
  by the permanent test above; KL7, threat-model.md:48-50 and the `bundled-imports.txt` row
  corrected. If no such fix fits V1, this needs a human ruling (it reopens the user-to-root path
  the task exists to close); it may not become a Known limit by default.
- Class: runtime code loading as root from user-writable paths compiled into bundled libraries
  (the plan's G5 threat line), reached without any flag the Helper controls.

| shape                                                                       | result                                                                                                   |
| --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `--version` (verify(), before every Connect / probe), Helper env            | loads Cellar `p11-kit-trust.dylib` + Cellar `libtasn1`; planted module constructor runs (MARKER uid=501) |
| anyconnect Connect argv, no `--servercert`, local TLS server                | loads Cellar p11-kit-trust + libtasn1                                                                    |
| anyconnect Connect argv with `--servercert` pin (fingerprint-probe shape)   | same loads                                                                                               |
| closed port (no TLS reached)                                                | same loads (at start-up)                                                                                 |
| `--protocol` gp, nc, pulse, f5, fortinet, array                             | each loads Cellar p11-kit-trust (count 1 each)                                                           |
| `<brew>/etc/gnutls/config` with `[provider] path = evil.dylib` (2 variants) | no marker: not loaded (KL9 "data, not code" holds for these shapes)                                      |

## Probe table (4b)

| #   | probe                                                                                                                                       | result                                                                                                                                                                                  |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P1  | install: clean bundle tree via debug `--install-openconnect --test-install-root`                                                            | exit 0, 16 files, manifest sorted, dirs 0755 / manifest 0644                                                                                                                            |
| P2  | install: `lib/libx.dylib` symlink to `/etc/hosts`                                                                                           | exit 1 `source file lib/libx.dylib refused`                                                                                                                                             |
| P3  | install: hard link in `lib/`                                                                                                                | exit 1 refused                                                                                                                                                                          |
| P4  | install: FIFO `lib/libfifo.dylib`                                                                                                           | exit 1 at once, no hang                                                                                                                                                                 |
| P5  | install: extra `.DS_Store` in source root                                                                                                   | exit 1 layout refused                                                                                                                                                                   |
| P6  | install: `lib/evil.so`                                                                                                                      | exit 1 not a dylib name                                                                                                                                                                 |
| P7  | install: 0600 source file                                                                                                                   | exit 1 refused                                                                                                                                                                          |
| P8  | install: source root is a symlink                                                                                                           | exit 1 `source directory . refused`                                                                                                                                                     |
| P9  | install: source `lib` a symlink to `lib2`                                                                                                   | exit 1 layout refused                                                                                                                                                                   |
| P10 | install: directory named `sub.dylib` in `lib/`                                                                                              | exit 1 refused                                                                                                                                                                          |
| P11 | install: destination `<id>` a symlink to an outside dir                                                                                     | exit 1, outside dir untouched                                                                                                                                                           |
| P12 | install: destination `openconnect` a symlink                                                                                                | exit 1, target untouched                                                                                                                                                                |
| P13 | install: leftover `openconnect.new` symlink to a dir holding `keep`                                                                         | exit 0, `keep` survives (symlink removed, not followed)                                                                                                                                 |
| P14 | install: leftover `openconnect.old/` containing a symlink to that dir                                                                       | exit 0, `keep` survives                                                                                                                                                                 |
| P15 | runtime loads of the copied openconnect (DYLD_PRINT_LIBRARIES)                                                                              | F1                                                                                                                                                                                      |
| P16 | planted p11-kit module, `--version`                                                                                                         | F1 (code ran)                                                                                                                                                                           |
| P17 | gnutls `config` `[provider]` shapes                                                                                                         | not loaded                                                                                                                                                                              |
| P18 | Homebrew strings in bundled Mach-Os (closed set found: share/locale, etc/vpnc/vpnc-script, etc/gnutls/{cert.pem,config}, p11-kit's 4 paths) | p11-kit paths are code (F1); the rest match KL8/9/15 and the pinned `--script=`                                                                                                         |
| P19 | `make security`                                                                                                                             | exit 2: gitleaks (commits) only, findings in commits 2542320 and 412255a, both only on `origin/task/030.01-…`, not this diff; cargo audit/deny, osv-scanner, gitleaks working tree pass |

## Check i (claims)

- task doc §8 KL7, threat-model.md:48-50 ("only for `pkcs11:` URLs the Helper never passes"),
  `packaging/bundled-imports.txt` p11-kit `_dlopen` row: broken by P15/P16; part of F1 (code fix,
  not wording).

## Notes (non-blocking)

- accept: `make security` gitleaks (commits) failure is outside this diff; KF-017 names only
  2542320, but 412255a (`crates/helper/tests/xpc_e2e.rs`, same 030.01 branch) also trips it; the
  orchestrator may want KF-017 widened.

## Commands run

| command                                                                             | exit          |
| ----------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`                                                                  | 0             |
| `git diff origin/dev...HEAD` (stat, files)                                          | 0             |
| `cargo build -p helper --bin helper` (make x)                                       | 0             |
| install probes P1–P14 (debug helper, /tmp/rev031)                                   | as table      |
| `env -i … openconnect --version / connect argv` with `DYLD_PRINT_LIBRARIES=1` (P15) | 0 / 1         |
| planted pkcs11 module + `--version` (P16), module removed after                     | 0             |
| gnutls config probes (P17), config removed after                                    | 0             |
| `make security`                                                                     | 2             |
| `node scripts/test-evidence.mjs check --app app --task-doc …`                       | 1 (reuse: no) |
