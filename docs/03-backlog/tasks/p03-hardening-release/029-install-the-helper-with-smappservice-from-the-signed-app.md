---
task: 029
title: [Desktop] Install the Helper with SMAppService from the signed app
type: Story
priority: P3
status: Ready
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [030, 031, 030.01]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §Architecture (Helper installed once via SMAppService), §Non-functional (Security, Packaging); app.md _Privileged helper and IPC_; ADR 0001
adr_refs: [0001]
fr_refs: [NFR-PKG-001, NFR-ARCH-001, NFR-SEC-002]
security_sensitive: true # privileged install path and the Helper's authorization of its one user
data_loss: false
estimate: 5
created: 2026-11-25
---

# 029 — [Desktop] Install the Helper with SMAppService from the signed app

## 1. Objective

Let a normal user install the Helper from the released app — no Terminal, no `sudo` — using
`SMAppService`, and keep the one-user rule: the first correctly signed Agent that connects
claims the Helper, and only that user can use it afterwards.

## 2. Scope

- Bundle (017/028): `Contents/Library/LaunchDaemons/dev.ofsazib.openconnect-ui.helper.plist`
  with `Label`, `BundleProgram = Contents/MacOS/helper`, `AssociatedBundleIdentifiers =
[dev.ofsazib.openconnect-ui]`, `RunAtLoad`, `KeepAlive`; no `--allowed-uid` (the claim
  replaces it); signed with the app (028).
- Agent `platform/helper_install`: `SMAppService.daemon(plistName:)` — `register()`,
  `unregister()`, `status`. Settings General section: `Helper: Installed / Needs approval /
Not installed` with `Install Helper…` / `Open Login Items…` / `Remove Helper`.
- First-run: the menu shows `Install the Helper to connect` with an `Install Helper…` item when
  `status` is `notRegistered`; `requiresApproval` → `Approve the Helper in System Settings →
Login Items` with the button.
- Helper claim (when started without `--allowed-uid`):
  - claim file `/Library/Application Support/dev.ofsazib.openconnect-ui/helper.toml`
    (root:wheel 0600, dir 0700): `schema_version = 1`, `owner_uid`;
  - no claim yet → the first connection whose peer passes 030's signature check (team id +
    bundle id of the Agent) claims it: the Helper writes `owner_uid` atomically and serves it;
  - a claim exists → peers must match `owner_uid` **and** pass 030's check;
  - `Unclaim {}` (new command, only from the owner): deletes the file — sent by `Remove Helper`
    before `unregister()`.
- `--allowed-uid` (002's dev install) keeps working and takes precedence (dev builds).
- Legacy dev install present (`/Library/LaunchDaemons/dev.ofsazib.openconnect-ui.helper.plist`)
  → Settings says `A developer install of the Helper is present — run make helper-uninstall
first` and `Install Helper…` is disabled (the app can't remove root files itself).

## 3. Out of Scope

- The signature check itself (030). Bundling openconnect (031). Updating the Helper on app
  update (035 re-registers).

## 4c. Technical Requirements — Desktop

- Design reference: 021's General section.
- Menus / windows: the Helper row in Settings; the first-run menu item.
- Platform code: `SMAppService` daemon APIs (objc2) behind a `HelperInstaller` trait.
- Threads: register/unregister/status on a worker.
- Stored data: the root-owned claim file (an uid only).
- Processes and IPC: launchd starts the Helper from inside the bundle; new `Unclaim {}` command;
  the peer check becomes "claimed uid + signed Agent" for release installs.
- OS states: reboot before login → the Helper runs, waits for its owner; another user logs in on
  the same Mac → refused (not the owner); app moved or deleted → `SMAppService` reports
  `notFound`; the Helper stops (launchd).
- Accessibility: Settings row and buttons labelled.

## 5. Functional Requirements

- NFR-PKG-001 — Helper part: the `.app` embeds the Helper and its LaunchDaemon plist, installed
  through `SMAppService`.
- NFR-ARCH-001 — release part: the Helper runs as a root LaunchDaemon installed by the app.
- NFR-SEC-002 — release part: only the owner uid with a correctly signed Agent can use the
  socket (with 030).

## 6. Acceptance Criteria

- The bundle contains the plist with exactly the keys in §2, and `check-release.sh` (028) checks
  it (NFR-PKG-001).
- `Install Helper…` calls `register()`; each `SMAppService.Status` maps to the stated UI; `Remove
Helper` sends `Unclaim` then `unregister()` (NFR-PKG-001).
- With no claim, the first signed Agent connection writes `owner_uid` (root 0600, atomic) and is
  served; an unsigned or wrongly signed peer can't claim (030's refusal) (NFR-SEC-002).
- With a claim, a peer of another uid, or the owner's uid without a valid signature, gets
  `PeerRejected` before any read (NFR-SEC-002).
- `Unclaim` from the owner deletes the file; from anyone else → refused (NFR-SEC-002).
- A Helper started with `--allowed-uid` ignores the claim file (dev path unchanged) (NFR-ARCH-001).
- A legacy dev install disables `Install Helper…` with the message (NFR-PKG-001).
- A corrupt claim file → the Helper refuses all peers and logs `claim file unreadable` (fails
  closed); `Remove Helper` then can't unclaim, and README says to delete the file with `sudo`
  (NFR-SEC-002).

## 8. Edge Cases

- Two signed Agents (two users) racing to claim → one write wins (atomic create, `O_EXCL`); the
  other is refused.
- Owner account deleted → nobody can use the Helper until `Remove Helper` (owner gone) — README
  documents `sudo rm` of the claim file.
- Known limits:
  1. Real-signature behaviour needs a Developer ID (028 Known limit 1); agents test the claim and
     install logic with fakes and the dev path.
  2. `SMAppService` may require approval in System Settings; the app can only guide the user.

## 8b. Hostile shapes

- Guard 1, the claim. Threat model: another local user or an unsigned process claiming the Helper
  first, or tampering with the claim file. Refused, each a §13 test: an unsigned peer on an
  unclaimed Helper; a peer signed by another team; a claim file that is a symlink, not root-owned,
  mode 0644, or has extra keys (fails closed); a second claim race (`O_EXCL`).
- Guard 2, `Unclaim`. Only the owner with a valid signature; extra fields refused; before Hello
  → `OutOfOrder`.

## 9. Dependencies

- 030 (signature peer check), 031 (openconnect bundled, so no root copy step is needed); through
  them 028.

## 9b. Interactions with merged work

- 002's dev install and `--allowed-uid`: unchanged and take precedence; its uninstall stays the
  way to remove a dev install.
- 006's command set gains `Unclaim`; its refusal table gains rows.
- 021's General section gains the Helper row.
- 028's `check-release.sh` gains the plist check.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `objc2-service-management`'s `SMAppService::daemonServiceWithPlistName`.

## 11. QA Notes

- With a Developer ID release: install the app, `Install Helper…` → approve in Login Items →
  connect works with no Terminal. `Remove Helper` → the claim file is gone, the daemon stops.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Bundle plist keys checked; status → UI table (fake installer).
- [ ] Claim: first signed peer writes the file; unsigned/other-team peer can't; race → one claim.
- [ ] Claimed: other uid / unsigned owner → `PeerRejected` before read.
- [ ] `Unclaim` owner / non-owner; extra fields; before Hello.
- [ ] Each Guard 1 claim-file shape → fails closed.
- [ ] `--allowed-uid` ignores the claim file.
- [ ] Legacy install detection disables Install.
- [ ] Signature checks via 030's verifier fake; real signing is QA (Known limit 1).

## 14. Spec Reference Summaries (Pre-fetched)

- §Architecture: the Helper is installed once via `SMAppService` (or an admin-prompt installer in
  dev builds); it verifies the peer's UID and code signature.
- §Non-functional: socket restricted; peer UID and code signature checked on every connection;
  `.app` with embedded Helper and LaunchDaemon plist.
- ADR 0001: install and update are more involved (`SMAppService`, signed bundle).
