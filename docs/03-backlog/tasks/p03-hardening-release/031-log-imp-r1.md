# 031 — implementation log, round 1

run: quick · mode: build · plan review: passed (031-log-rev-r1-plan-b2.md) · result: blocked (D9 / N1)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `git pull --rebase origin task/031-…` | 0 | f5b53eb |
| `curl -sSfL -o oc.tgz https://www.infradead.org/openconnect/download/openconnect-9.21.tar.gz` (own temp dir; sha256 `5b32369467db6e5f317aa1ed12cfcbb81ed00bdbc765450b6bfcbdc300944a58`, the Homebrew formula's URL) | 0 | f5b53eb |
| `grep -n "execl\|execv\|posix_spawn\|system(\|popen" *.c` and `sed -n` of each hit's caller | 0 | f5b53eb |
| `strings -a …/libopenconnect.5.dylib \| grep /usr/bin/open` (Homebrew build) | 0 | f5b53eb |
| files edited: this log only | — | — |

## Not run

| what | why |
| --- | --- |
| every Test table row, the build, `make security`, T83 | stopped before code by N1: two exec call sites need a human ruling (Notes) |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| hpke.c:71 spawns a compiled-in default program on a server-chosen trigger | root openconnect exec whose target is not only from a flag `args::build` never emits | every `exec*`/`posix_spawn`/`system`/`popen` call in openconnect 9.21 `*.c` (table below) | not fixed: ruling needed |

## Notes

Exec call sites in openconnect 9.21 (`libopenconnect.5.dylib`, P11), as N1 asks:

| file:line | target source | flag |
| --- | --- | --- |
| `script.c:680` `execl("/bin/sh", "/bin/sh", "-c", script)` | `vpninfo->vpnc_script` = `--script` | `--script`: emitted by `args::build`, always the constant `paths::VPNC_WRAPPER` (pinned, in the manifest) — passes D9 |
| `tun.c:492` `execl("/bin/sh", …, vpninfo->vpnc_script)` | `--script` value, path only taken with `--script-tun` | `--script-tun`: never emitted — passes |
| `auth.c:1351` `execv(csd_argv[0], …)` | `--csd-wrapper`, else a server-downloaded CSD binary, which `auth.c:1183` refuses unless `--csd-user` was given | `--csd-wrapper` / `--csd-user`: never emitted — passes |
| `auth-juniper.c:240` `execl(vpninfo->csd_wrapper, …)` | `--csd-wrapper` | never emitted — passes |
| `gpst.c:1047` `execv(hip_argv[0], …)` | `--csd-wrapper` (`gpst.c:921` returns without it) | never emitted — passes |
| `hpke.c:71` `posix_spawn(vpninfo->external_browser, [browser, sso_login])` | `--external-browser`, **else the compile-time default `DEFAULT_EXTERNAL_BROWSER` (`library.c:99-100`), `/usr/bin/open` in Homebrew's build (string present in the bottle)**; reached from `library.c:1867` when the **server's** auth reply sets `sso-v2-browser-mode` = `external` (`auth.c:449`); argv[1] = the server-chosen login URL | **not only from a flag: STOP (N1)**. The Helper's password run (no `--non-inter`) can reach it, so a malicious or compromised gateway can make the root openconnect run `/usr/bin/open <server URL>` as root |
| `ntlm.c:210` `execv("/usr/bin/ntlm_auth", …)` | a constant system path (SIP-protected `/usr/bin`, absent on stock macOS); reached on NTLM proxy or HTTP auth (`try_http_auth` is on by default, `library.c`) | **not from a flag: needs a ruling (N1)**; the target is root-owned and absent, so no user-writable code runs |

Options for the human ruling (orchestrator):

| site | option | effect |
| --- | --- | --- |
| hpke.c:71 | (a) `args::build` always emits a constant `--external-browser=/usr/bin/false` for the Helper's runs (like `--script=`); D9 row: target = that constant | a server-forced external SSO spawns `/usr/bin/false`, root runs nothing else; test: argv contains it for every `AuthInput` |
| hpke.c:71 | (b) accept `/usr/bin/open` as root with a server URL as a Known limit | rejected by N1 (no Known limit) unless the human rules otherwise |
| hpke.c:71 | (c) refuse the Connect when the gateway asks for external SSO (parse openconnect's "Spawning external browser" line) | after the spawn; too late |
| ntlm.c:210 | (a) allow-list with target source "constant SIP-protected `/usr/bin/ntlm_auth`" | no user-writable code; still a root exec of a fixed system program on a server's NTLM challenge |
| ntlm.c:210 | (b) `--no-http-auth`? not an openconnect 9.21 flag for NTLM helper only; a human ruling may still choose (a) | — |

Recommended: hpke.c:71 → (a) (a small change to `args::build`, task 005's argv; core tests T-argv); ntlm.c:210 → (a). Either is a scope change to the plan (D9 rows and an `args.rs` row) and needs the ruling before the build continues.
