# Security policy

## Supported versions

Only the latest release gets security fixes. Upgrade with `brew upgrade --cask openconnect-ui`
(or download the latest release) before reporting.

| Version | Supported |
| --- | --- |
| latest release | yes |
| any older release | no |

## Reporting a vulnerability

Please don't open a public issue. Report it privately through GitHub's private vulnerability
reporting: <https://github.com/ofsazib/openconnect-ui/security/advisories/new>.

Include the app version (`ocui --version`, or Get Info on the app in Finder), the macOS version and Mac
architecture, the steps to reproduce, and what an attacker gains. Replace real server hosts,
usernames, passwords, one-time codes and Session cookies with placeholders such as
`vpn.example.com` and `demo`.

## What happens next

| Step | Target |
| --- | --- |
| Acknowledgement of your report | within 7 days |
| First assessment (accepted or declined, with the reason) | within 14 days |
| Fix or mitigation released | within 90 days of the report, sooner for severe issues |

You are credited in the advisory unless you ask not to be. These are targets of a
single-maintainer project, not a contract.

## Scope

In scope:

- The privileged Helper: its command set over its XPC Mach service, the peer check on each
  message, the pinned openconnect copy and its manifest check, the install and uninstall scripts.
- Keychain storage of the VPN password, TOTP secret and Session cookie, and how the Agent hands
  them to openconnect (stdin only).
- IPC between the Agent, the Helper and `ocui`, and any other local input the app accepts.
- The release packaging: the bundle, its signatures, the Homebrew cask and the release workflow.

Out of scope:

- Bugs in OpenConnect itself or in the libraries it loads: report them upstream
  (<https://www.infradead.org/openconnect/>); tell us too if the bundled copy needs an update.
- Issues that need an attacker who already runs code as root or as your user with full access.
- The VPN server and its configuration.
