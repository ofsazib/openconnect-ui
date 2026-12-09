# Threat model — OpenConnect UI

One page, written at `/keel-init` and updated by any task that adds an entry point, a data store,
an integration or a role. The reviewer checks a `security_sensitive` task against it.

## Assets

- VPN password, TOTP secret and Session cookie (Keychain).
- Server fingerprint pins in Profiles (a changed pin enables a MITM).
- Root execution in the Helper (anything it runs, runs as root).
- The user's traffic, routes and DNS while a Tunnel is up (and after it goes down).

## Actors and trust boundaries

- **Logged-in user** — trusted; drives the Agent.
- **Other local processes and users on the Mac** — untrusted; may connect to the Helper's XPC Mach service,
  read argv/env of processes, read world-readable files.
- **Network attacker** — untrusted; may impersonate the VPN gateway or intercept traffic.
- **Malicious or compromised VPN server** — untrusted; controls openconnect's output, pushed
  routes, DNS and vpnc-script environment.

Boundaries: Agent (user) ⇄ Helper (root) over the XPC Mach service `<bundle id>.helper`; Helper → openconnect (child,
stdin/stdout); Agent → openconnect `--authenticate` (child, as the user, stdout only; task 020,
SSO); openconnect ⇄ gateway (TLS/DTLS); Agent ⇄ Keychain; Agent ⇄ `profiles.toml` and
`settings.toml`.

## Entry points

- Helper XPC Mach service (every IPC command).
- openconnect stdout/stderr parsed by the Helper/Agent.
- `profiles.toml`, `settings.toml` (and later, imported AnyConnect XML / command lines).
- The Wi-Fi SSID from CoreWLAN and the Location authorization (task 023).
- Keychain items read by the Agent.
- OS events: network change, sleep/wake, notifications actions.
- URL scheme (if added later).
- The Agent control socket (task 036): the `ocui` command-line companion's requests to the Agent. Accepted risk below.
- SSO sign-in (task 020): the login URL the gateway chooses in its reply, which the Agent's
  `openconnect --authenticate --external-browser=/usr/bin/open` child hands to `/usr/bin/open`
  as the user (any URL `open` accepts, no click). Accepted risk below.
- vpnc-wrapper (task 025): openconnect runs `/Library/PrivilegedHelperTools/<bundle id>/openconnect/etc/vpnc-wrapper`
  as root for every Tunnel; of the app's variables it reads only `OCUI_ROUTING_MODE`,
  `OCUI_INCLUDE_<n>` and `OCUI_EXTRA_<n>` (a Profile's routes) and `OCUI_DNS_MODE`,
  `OCUI_DNS_<n>` and `OCUI_SEARCH_<n>` (its DNS servers and search domains, task 026), each
  validated in the Agent, at the Helper's decode and again in the wrapper, and runs only the
  pinned vpnc-script beside it.
- openconnect copy install (task 031): `helper --install-openconnect` (root) reads the app's
  `Contents/Helpers/openconnect` tree, which the user can write; it copies only world-readable,
  single-link regular files of a closed layout through `O_NOFOLLOW` fds and trusts their bytes
  (task 031 Known limit 14). The bundle step overwrites the copy's compiled-in p11-kit config and
  module paths, gnutls' `/etc/gnutls/pkcs11.conf`, `<brew>/etc/gnutls/cert.pem` and
  `<brew>/etc/gnutls/config` (task 031.02) and openconnect's default vpnc-script path
  with `/System/ocui-none` (a path that cannot exist), and fails on every other run holding a
  `/` in any section of a bundled Mach-O but its listed code sections (task 034.01: code is not
  read; split at bytes outside 0x20-0x7e) unless it is a `keep`
  row of `packaging/bundled-paths.txt`, plain (no Homebrew prefix, and no word that is an absolute
  path of two or more names, that has a first name on `lib.sh ROOT_ENTRIES` (the entries of `/`),
  or that has such a name just before a `/` or, holding a `/`, at its end, task 034.02) or, as a whole, `/System/ocui-none` or a path under the
  sealed-volume prefixes `/usr/lib/` and `/System/Library/Frameworks/`; a dependency outside the
  copy must be under those two prefixes (task 031 rounds 2-4; paths built at run time, UTF-16 or
  UTF-32 (`wchar_t`) text, bytes holding no `/` that continue a passing run past a non-printable byte (`/tmp\x01evil`) and bytes placed by hand in a listed code section are
  not seen, task 031 Known limit 18, task 034.01 Known limit 2, and the plain shapes of task
  034.02 Known limits K1, K2, K4-K6 in the `packaging/bundled-paths.txt` header pass); so the root openconnect loads no PKCS#11 module and maps images only from the copy,
  `/usr/lib/` and `/System/Library/` (shown by `DYLD_PRINT_LIBRARIES` with planted modules, task
  031 T71). It still reads `<brew>/share/locale` (not in the C locale; task 031 Known limit 15);
  it trusts no CA (`--no-system-trust`, no `--cafile`: the Server fingerprint pin decides every
  TLS session) and reads its gnutls priorities only from the copy's `etc/gnutls-config`
  (`GNUTLS_SYSTEM_PRIORITY_FILE`; task 031.02, T14); its external
  browser is always `/usr/bin/false` (`--external-browser=`, task 031 Known limit 17).
- SSO sign-in (task 020): openconnect's `127.0.0.1:29786` listener for the browser's redirect,
  open to every local process and user while a sign-in runs. Accepted risk below.

## Top threats (STRIDE) and the control for each

| Threat | Where | Control (invariant, standard or test) |
|---|---|---|
| Spoofing | Helper XPC Mach service (another local process poses as the Agent); gateway impersonation | Project rule _Helper command set_ (XPC: per-message audit-token UID and, release builds, libxpc's code-signing requirement); Server fingerprint pinning with `--servercert` (FR-CERT-001) |
| Tampering | IPC frames, `profiles.toml`, `settings.toml`, openconnect output, pushed routes | validate-at-boundary; versioned length-limited IPC with refusal tests; Helper never takes a path, program or free-form argument |
| Repudiation | Connect/disconnect actions | Local Agent and Helper logs with timestamps and Profile ids (no audit-trail decision needed for a single-user app) |
| Information disclosure | argv/env of openconnect, logs, crash output, IPC errors | Project rule _VPN credentials only in the Keychain_; secure-storage; no-pii-in-logs; no-secrets-in-code; redacted `Debug` tests |
| Denial of service | Helper XPC floods, reconnect storms | Frame size limit, one active Tunnel, Reconnect policy backoff with a give-up limit (FR-RECON-004) |
| Elevation of privilege | Helper running as root | authz-deny-by-default; fixed command set; openconnect, its dylibs, vpnc-script and vpnc-wrapper run only from the root-owned copy checked against its root-owned SHA-256 manifest (task 031, ADR 0013; `--script=` is always the wrapper, ADR 0008); the copy step refuses bundled files importing a loader or exec call outside `packaging/bundled-imports.txt` and neutralises or refuses every run holding a `/` in any section of a bundled Mach-O but its listed code sections (task 034.01: code is not read) that is not a `keep` row of `packaging/bundled-paths.txt` or, as a whole, `/System/ocui-none` or under the sealed-volume prefixes `/usr/lib/`, `/System/Library/Frameworks/` (task 031 Known limit 18); Profile routes validated in the Agent, the Helper and the wrapper (task 025); `Command` with an argument list, never a shell |

## Accepted risks

- A process running as the same user can still ask the Keychain for the password (macOS shows
  the access prompt unless the item's ACL allows it). Owner: the user; mitigated by the item's
  access-control list naming only the Agent.
- The app installs the Helper through the administrator prompt running its bundled script
  (task 029, ADR 0013), and `make helper-install` runs the same script with sudo; with no team id
  the Helper checks the peer UID only. A user-level process
  that can write the app can change the script before the user approves (task 029 Known limit 1).
  The Homebrew cask's `postflight_steps` runs the same bundled `install.sh` under sudo (task 048,
  spec A7) with no argument: the allowed uid is `SUDO_UID`, which sudo sets to the uid of the user
  running brew (helper-install.sh refuses 0); `#!/bin/bash -p` and `env -i` keep the caller's
  environment (`sudo -E`) away from root's bash and from helper-install.sh. Its result marker
  `{{temp}}/ocui-helper-installed` is removed by two user-level `remove` steps, before install.sh
  and last (task 048.01); the source check allows `remove` only with that literal path and no
  keyword. The release jobs check
  the rendered cask in two layers: its Ruby source, parsed by Prism, holds only a closed list of
  DSL calls with literal arguments (`scripts/release/cask-source-check.rb`; no `caveats`, no Ruby
  outside the `cask` block, no `depends_on cask:`), and Homebrew's JSON form of it holds exactly
  the app, the postflight block, the uninstall directives and the zap with pinned values
  (`scripts/release/cask-sudo-check.mjs`). Not covered: the values neither check pins (arch, version, sha256 including :no_check, url, name, desc, homepage, livecheck), so a template edit can point the cask at another zip whose install.sh the postflight runs as root (held only by release-cask.test.mjs's golden casks and review); a Homebrew change to what an allowed call does with its pinned value; a Ruby other than Homebrew's parsing the file differently from Prism; and a user editing their local tap (they already have sudo); on a Homebrew older than 7.0.10, where {{temp}} is the shared /private/tmp, a file or link at {{temp}}/ocui-helper-installed owned by another local account, which the user-level remove can't delete (the postflight then fails, or prints the success line wrongly, or writes install.sh's stdout through a dangling link as the user) (task 048.01 K1).
- SSO login URL (task 020): during a sign-in the gateway picks the URL openconnect passes to
  `/usr/bin/open`, so it could open any scheme `open` accepts (`file://`, app URL schemes,
  `https` to any host). Accepted because a sign-in starts only after the Server fingerprint is
  pinned (013's probe and trust run first), so only a gateway the user trusted chooses the URL;
  an `https:`-only external-browser wrapper is deferred to a later task. Owner: the project
  owner (decision at task 020's review).
- SSO redirect listener (task 020): another local process can connect to, or hold first,
  openconnect's `127.0.0.1:29786` listener during a sign-in. Holding the port makes openconnect
  fail to listen, and a request it sends first may end that sign-in: either way the sign-in fails (a denial
  of service). It cannot take the token: the browser's redirect carries it to openconnect, and
  the Session cookie openconnect gets for it goes only to its stdout pipe, read by the Agent.
  Accepted; owner: the project owner (decision at task 020's review).
- Agent control socket (task 036): a process running as the same user (the peer euid must
  equal the Agent's; in a team-id build also the `<bundle id>` or `<bundle id>.cli` code signature) can bring the menu or Settings forward (`Activate`, task 037), list
  Profiles and connect or disconnect one, as the menu can. No control message has a secret
  field: the socket carries Profile ids, names, server hosts, IP addresses and short status
  texts only. The boundary is strict parsing on both sides: frames of 1..=64 KiB, serde with
  `deny_unknown_fields`, unknown fields and messages refused, `Hello` first and then one
  command. The schema test (G1-6, `ocui_core::control` `schema_tests`) checks message shape,
  not values, and its source check of `control/mod.rs` matches serde impls and derives by last
  path segment without walking nested items, and reads nothing else, so everything else passes
  it, for example: an impl of a `use … as` alias, an impl in a `const _` block or `fn` body, a
  `macro_rules!`-made serde type, aliased derives, a derive inside `cfg_attr`; an impl inside a
  `static`, a trait or impl body, or another macro's input (task 036 Known limit 14).
  Accepted; owner: the project owner (decision at task 036's review round 3).
