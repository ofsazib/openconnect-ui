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
- **Other local processes and users on the Mac** — untrusted; may connect to the Helper socket,
  read argv/env of processes, read world-readable files.
- **Network attacker** — untrusted; may impersonate the VPN gateway or intercept traffic.
- **Malicious or compromised VPN server** — untrusted; controls openconnect's output, pushed
  routes, DNS and vpnc-script environment.

Boundaries: Agent (user) ⇄ Helper (root) over the Unix socket; Helper → openconnect (child,
stdin/stdout); Agent → openconnect `--authenticate` (child, as the user, stdout only; task 020,
SSO); openconnect ⇄ gateway (TLS/DTLS); Agent ⇄ Keychain; Agent ⇄ `profiles.toml`.

## Entry points

- Helper Unix socket (every IPC command).
- openconnect stdout/stderr parsed by the Helper/Agent.
- `profiles.toml` (and later, imported AnyConnect XML / command lines).
- Keychain items read by the Agent.
- OS events: network change, sleep/wake, notifications actions.
- URL scheme and CLI companion (if added later).

## Top threats (STRIDE) and the control for each

| Threat | Where | Control (invariant, standard or test) |
|---|---|---|
| Spoofing | Helper socket (another local process poses as the Agent); gateway impersonation | Project rule _Helper command set_ (peer UID + code signature check); Server fingerprint pinning with `--servercert` (FR-CERT-001) |
| Tampering | IPC frames, `profiles.toml`, openconnect output, pushed routes | validate-at-boundary; versioned length-limited IPC with refusal tests; Helper never takes a path, program or free-form argument |
| Repudiation | Connect/disconnect actions | Local Agent and Helper logs with timestamps and Profile ids (no audit-trail decision needed for a single-user app) |
| Information disclosure | argv/env of openconnect, logs, crash output, IPC errors | Project rule _VPN credentials only in the Keychain_; secure-storage; no-pii-in-logs; no-secrets-in-code; redacted `Debug` tests |
| Denial of service | Helper socket floods, reconnect storms | Frame size limit, one active Tunnel, Reconnect policy backoff with a give-up limit (FR-RECON-004) |
| Elevation of privilege | Helper running as root | authz-deny-by-default; fixed command set; pinned and checked openconnect path; `Command` with an argument list, never a shell |

## Accepted risks

- A process running as the same user can still ask the Keychain for the password (macOS shows
  the access prompt unless the item's ACL allows it). Owner: the user; mitigated by the item's
  access-control list naming only the Agent.
- Development builds use an admin-prompt installer instead of `SMAppService` and skip the code
  signature peer check (UID check only). Release builds must not.
