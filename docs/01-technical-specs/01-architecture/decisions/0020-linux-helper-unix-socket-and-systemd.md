# 20. Linux Helper: a systemd service behind a root-owned Unix socket with per-read peer credentials

- Status: accepted
- Date: 2026-12-10

## Context

Spec A8 adds an Ubuntu 24.04 x86_64 build. The Helper still runs openconnect as root and takes
the fixed, versioned command set of tech §Helper (ADR 0001), but Linux has no XPC (ADR 0012) and
no code signatures, so the transport, the peer check, the pinned openconnect and the install all
need a Linux design. Task 050 compared the two candidates and tested the result in a throwaway
prototype: a stand-in Helper with the hardened unit below, on an Ubuntu 24.04 Kiri machine with
systemd 255 and Ubuntu's openconnect 9.12, connected to the `make it` ocserv fixture.

## Decision

On Linux the Helper is a root systemd service, socket-activated on a root-owned Unix stream
socket (`/run/dev.ofsazib.openconnect-ui/helper.sock`, mode 0660). Each read must carry kernel
`SCM_CREDENTIALS` naming the allowed uid (`PassCredentials=yes` on the listener), checked on top
of `SO_PEERCRED` at accept. openconnect runs only from `/usr/sbin/openconnect` after an
owner/mode/type check of the binary and the path to it. Rejected: system D-Bus with a polkit
action (option b, below).

## Consequences

- One transport per OS: XPC on macOS (ADR 0012, A1, unchanged), this socket on Linux. The frame,
  the `Hello` version, the command set and the sans-IO sessions in `crates/core::ipc` are shared
  unchanged. Only the carrier differs (a length-prefixed frame on the stream instead of an XPC
  `{data}` dictionary).
- Linux has no code-signature check, so every process running as the allowed uid is trusted
  (Known limit 1). That is the same trust as a macOS dev build.
- **Revisit trigger:** a Linux code-identity mechanism the Helper can check per message becomes
  practical (for example a signed-binary check through IMA/fs-verity on stock Ubuntu), or the
  supported distro list grows beyond Ubuntu 24.04.

## Detail (binding for tasks 051–056)

### Transport comparison

|                  | (a) Unix socket + `SO_PEERCRED`/`SCM_CREDENTIALS` (chosen)                                                                                                                                                    | (b) system D-Bus + polkit action                                                                                                                                                                                                 |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Peer identity    | The kernel attaches the sender's pid/uid/gid to every `skb` when the listener has `SO_PASSCRED`. A stream `recvmsg` never merges bytes from two senders, so every byte of every frame has a known sender uid. | The bus daemon gets the client's creds once per bus connection (its own `SO_PEERCRED`). The Helper asks `GetConnectionUnixUser` per sender name, so identity is bound to the bus connection.                                     |
| Message model    | The existing 4-byte length + JSON frame and sessions, unchanged.                                                                                                                                              | Either frames wrapped in a byte-array method (D-Bus only as a pipe) or the command set rewritten as D-Bus methods (a second message model, as ADR 0012 rejected for `NSXPCConnection`).                                          |
| Events           | `Subscribe` stays a per-connection stream.                                                                                                                                                                    | Signals are broadcast by default. `CookieIssued` carries the Session cookie, so every event would have to be a unicast signal plus a bus policy that denies eavesdropping. One mistake there leaks a secret to every local user. |
| Authorization    | uid equality, as on macOS (`PeerPolicy`).                                                                                                                                                                     | polkit's defaults (`allow_active`) admit any active local user, not one uid. The uid check is still needed, so polkit adds a second policy file without replacing anything.                                                      |
| Moving parts     | One socket unit, one service unit.                                                                                                                                                                            | A bus policy file (`/usr/share/dbus-1/system.d`), a polkit action file, a D-Bus crate (zbus) in the root Helper.                                                                                                                 |
| Leaves uncovered | Same-uid processes (Known limit 1); root.                                                                                                                                                                     | The same two, plus the bus daemon and polkit in the trust path, and signal routing.                                                                                                                                              |

**Why (a).** It keeps the frame, version and command set byte for byte. Its per-message
identity is stronger than the macOS Unix socket's was (A1): Linux names each read's sender, while
macOS's `LOCAL_PEERTOKEN` only named the socket's last user. It also adds no daemon or policy
language to the trust path.

**One connection = one peer on Linux.** `SO_PEERCRED` records the process that called `connect()`
and never changes. A file descriptor can still reach another process: through `fork`, through
`exec`, or passed with `SCM_RIGHTS`. A process of another uid that gets the fd and writes to it
sends bytes that carry **its own** credentials, so the per-read `SCM_CREDENTIALS` check refuses
them. The prototype showed this: an fd passed from uid 501 to uid 65534 was refused on the first
read, `creds (pid, 65534, 65534)`. A fork or exec that keeps the same uid is the same principal and
is allowed by design (Known limit 1). The check therefore binds every frame to the allowed uid,
not just the connection.

**Prototype finding (binding).** `SO_PASSCRED` must be set on the **listening** socket before any
client connects: systemd's `PassCredentials=yes`, inherited by each accepted socket. When the
prototype set it only after `accept`, bytes the client had already queued arrived with no
credentials (`pid 0`, uid 65534, the overflow uid). A read whose control data has no
`SCM_CREDENTIALS`, more than one, or a uid other than the allowed one is a refusal
(`PeerRejected`, connection closed), never a pass.

### Peer check (task 053)

1. At `accept`: `SO_PEERCRED` uid ≠ allowed uid → close the connection before reading a byte.
2. Every `recvmsg` (the buffer gets `CMSG_SPACE` for exactly one `ucred`): exactly one
   `SCM_CREDENTIALS` with uid = allowed uid, else `PeerRejected` and close. Frames are assembled
   from checked reads only. `MSG_CTRUNC` is a refusal.
3. Then the existing gate and sessions: `Hello` version, `FrameLen` cap (64 KiB), unknown fields,
   `KNOWN_REQUESTS`; a default branch that refuses.
4. The allowed uid comes from `--allowed-uid` only. On Linux there is no console-user fallback,
   because the active seat's user changes. With no flag the Helper serves nobody: it refuses every
   connection at step 1 and logs `allowed_uid_missing` (an id, no personal data). Uid 4294967295
   is refused, as on macOS.
5. `PeerPolicy` and `IpcError::PeerRejected` are reused. The Linux socket code lives in one
   `#[cfg(target_os = "linux")]` module of the Helper (`platform/linux/socket.rs`). The Helper's
   `clippy.toml` bans on Unix-socket types stay, and that one module is the only place allowed by
   `#[expect(clippy::disallowed_types, reason = "ADR 0020")]`. The macOS G5 binary-imports check
   is unchanged and macOS-only.

### Socket and systemd units (task 053 adds them under `packaging/linux/`; 055 ships them)

`dev.ofsazib.openconnect-ui-helper.socket`:

```ini
[Socket]
ListenStream=/run/dev.ofsazib.openconnect-ui/helper.sock
SocketUser=root
SocketGroup=root            # replaced by the install drop-in (below)
SocketMode=0660
DirectoryMode=0755
PassCredentials=yes
Accept=no
[Install]
WantedBy=sockets.target
```

`dev.ofsazib.openconnect-ui-helper.service`. Every setting below except `StateDirectory` ran in the prototype, and
openconnect connected to the ocserv fixture with them, with `tun0` up, `10.217.66.0/24 dev tun0`
routed by vpnc-script and the Session cookie printed. openconnect ran with `CapEff`/`CapBnd` =
`0x3000` (NET_ADMIN + NET_RAW) and `NoNewPrivs: 1`. `systemd-analyze security` exposure: 4.0 (OK).

```ini
[Unit]
Requires=dev.ofsazib.openconnect-ui-helper.socket
After=network-online.target
[Service]
Type=simple
User=root
ExecStart=/usr/lib/openconnect-ui/helper      # --allowed-uid comes from the install drop-in
Restart=on-failure
KillMode=mixed
TimeoutStopSec=30
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
NoNewPrivileges=yes
CapabilityBoundingSet=CAP_NET_ADMIN CAP_NET_RAW
AmbientCapabilities=
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK
DevicePolicy=closed
DeviceAllow=/dev/net/tun rw
DeviceAllow=/dev/ptmx rw
DeviceAllow=char-pts rw
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
ProtectClock=yes
ProtectHostname=yes
RestrictNamespaces=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallArchitectures=native
UMask=0077
StateDirectory=dev.ofsazib.openconnect-ui   # not in the prototype: the Helper's state file, if 053 needs one
```

- **Socket activation: yes.** systemd creates the socket with its owner and mode before the
  Helper runs, so the Helper has no `chown`/`chmod` race on `/run`. Connections queue while the
  Helper restarts after an upgrade.
- **`KillMode=mixed`, not the default.** With `control-group`, SIGTERM reached openconnect and the
  Helper at once, and openconnect's disconnect run of vpnc-script failed (`Failed to spawn script
… for disconnect: Interrupted system call`). With `mixed`, the Helper receives SIGTERM alone,
  disconnects the Tunnel (SIGTERM to openconnect, then waits), and openconnect's vpnc-script
  disconnect runs. The prototype showed it clean. systemd then SIGKILLs whatever is left after
  `TimeoutStopSec`.
- **`DeviceAllow` for the pty (prototype finding, binding for 053).** The macOS Helper puts
  `STDBUF1=L` in openconnect's environment so the `--printcookie` line arrives at once (task 008).
  That variable is a BSD/macOS libc feature, and **glibc ignores it**. In the prototype the cookie
  line stayed in openconnect's stdout buffer until openconnect exited. On Linux, openconnect's
  stdout is the replica side of a pty (glibc line-buffers a tty), which needs `/dev/ptmx` and
  `char-pts`. Rejected: GNU `stdbuf` (an `LD_PRELOAD` into the root openconnect).
  stdin and stderr stay pipes.
- `ProtectKernelTunables=yes` and no `ReadWritePaths` passed: vpnc-script set the address and
  route through netlink. DNS on Ubuntu goes through systemd-resolved (`resolvectl` over its
  socket in `/run/systemd/resolve`, allowed by `AF_UNIX`). The fixture pushes no DNS, so the DNS
  path was **not** exercised. Task 053's acceptance run checks it with a DNS-pushing gateway or a
  Profile DNS override (task 026), and adds `ReadWritePaths=` only for a path a failure names.
- Not set, on purpose: `PrivateNetwork` (openconnect must reach the gateway and configure the
  host's own interfaces), `PrivateDevices` (it hides `/dev/net/tun`; `DevicePolicy=closed` plus
  `DeviceAllow` is the narrower form), and `IPAddressDeny` (the gateway can be any address).

**Install drop-ins** (written as root by `helper-setup`, 0644 root:root, under
`/etc/systemd/system/<unit>.d/50-allowed-user.conf`):

- service: `ExecStart=` then `ExecStart=/usr/lib/openconnect-ui/helper --allowed-uid <uid>`;
- socket: `SocketGroup=<the allowed user's primary group>`.

The file mode is a first filter only. On Ubuntu's default user-private groups it admits only that
user. Where the primary group is shared, other members can connect and are refused at step 1. No
new group is created and no re-login is needed. The prototype showed both: uid 65534 outside the
group got `EACCES` at `connect`, and uid 1500 inside the group was refused at `SO_PEERCRED`.

### Pinned openconnect and its check (task 053; replaces macOS's copy check, task 031)

- Paths: `/usr/sbin/openconnect` (package `openconnect`; `/sbin` is a symlink to `usr/sbin` on
  24.04, so the pin is the `/usr/sbin` path). The vpnc-script is `/usr/share/vpnc-scripts/vpnc-script`
  (package `vpnc-scripts`). The wrapper (ADR 0008) is `/usr/lib/openconnect-ui/vpnc-wrapper`, from
  our `.deb`. `--external-browser=/usr/bin/false` (coreutils) stays. On the prototype host all
  four were `root:root`, 0755, regular, one link.
- Check, before each run, for the binary, the vpnc-script and the wrapper: open `/`, then each
  component with `openat(O_NOFOLLOW | O_CLOEXEC)` (`O_DIRECTORY` for each directory,
  `O_NONBLOCK` for the file), relative to the directory above. Each directory `fstat`: a
  directory, uid 0, `mode & 0o022 == 0`. The file `fstat`: a regular file, uid 0,
  `mode & 0o022 == 0`, `st_nlink == 1`. Any other shape refuses with
  `UnavailableReason` (053 maps it to the message "openconnect is missing or unsafe; reinstall the
  openconnect package"). The prototype refused a group-writable wrapper and a symlinked one
  (`ELOOP`).
- Run the checked file through its fd (`execveat(fd, "", …, AT_EMPTY_PATH)` or `/proc/self/fd/<n>`)
  so the file checked is the file run. This closes the check-then-exec swap that a path-based exec
  leaves (task 031 Known limit 2's shape).
- POSIX ACLs: when a file has an ACL, its group mode bits are the ACL mask, and the mask caps every
  named entry. So `mode & 0o022 == 0` also means no named user or group can write. No separate ACL
  read is needed (unlike macOS).
- Not checked (stated limit): the shared libraries openconnect loads (root-owned via dpkg under
  `/usr/lib`). Only root can change them, and root is out of scope.
- **Version:** Ubuntu 24.04 ships openconnect **9.12**; macOS bundles 9.21. The prototype showed
  `--no-system-trust` + `--servercert` (pin decides; the probe pin prints the server's pin) and
  `--external-browser` work on 9.12. Task 053's acceptance run covers the rest of `args::build`'s
  flags and the output parser (task 018 prompts) on 9.12, and widens `version.rs`'s supported range
  to 9.12 only for the Linux build.

### `.deb` install, upgrade, remove (task 055)

- Files: `/usr/lib/openconnect-ui/{helper,vpnc-wrapper,helper-setup}` (0755 root), the two units in
  `/usr/lib/systemd/system/`. `Depends: openconnect, vpnc-scripts, systemd`.
- `postinst configure`: `systemctl daemon-reload`. The installing uid is `SUDO_UID`, else
  `PKEXEC_UID`, never 0. If one is found, run `helper-setup --uid <uid>`, which writes the two
  drop-ins, then `systemctl enable --now <socket>` and `systemctl try-restart <service>`. If none
  is found (App Center / PackageKit, unattended), enable the socket anyway. The Agent finds the
  Helper refusing it and offers "Finish setup". That runs `pkexec /usr/lib/openconnect-ui/helper-setup`
  (polkit `auth_admin`), which takes the caller from `PKEXEC_UID`, the Linux counterpart of the
  macOS admin-prompt fallback.
- `prerm remove|upgrade`: `systemctl stop <service> <socket>` (the Tunnel is torn down cleanly:
  `KillMode=mixed`, above). `postrm remove`: `daemon-reload`. `postrm purge`: delete the drop-ins
  and `/var/lib/dev.ofsazib.openconnect-ui`. The user's Profiles and Secret Service items are left
  alone (user data, as on macOS).
- Upgrade: the stop in the old `prerm` and the start in the new `postinst` drop the Tunnel. The
  Agent shows Disconnected, and the Reconnect policy reconnects through the new Helper.

### OS states

- **Agent crash or kill:** the Helper keeps the Tunnel (NFR-REL-001). The prototype's Tunnel stayed
  up after its client exited. The restarted Agent reconnects to the socket and `Subscribe`s.
- **Logout:** the service is system-wide and does not belong to the session, so the Tunnel stays up
  until a `Disconnect`, as on macOS. The Agent (a session process) exits with the session.
- **`apt remove` while a Tunnel is up:** `prerm` stops the service, and the Tunnel is torn down
  cleanly before the files go. The prototype showed `systemctl stop` remove `tun0` and its route.
- **Helper restart by systemd mid-Tunnel:** openconnect is in the unit's cgroup and stops with it.
  The Agent sees Disconnected and the Reconnect policy runs (task 053 §8).
- **Agent and Helper versions differ** (a partial upgrade): the existing `Hello` version check
  refuses (`UnsupportedVersion`), the prototype refused version 1.

### Hidden macOS-only features and the `core` value (tasks 051, 053, 054)

`ocui_core::PlatformCapabilities` (task 051 adds it) is a plain value with one `bool` each:
`kill_switch`, `trusted_networks`, `launch_at_login`, `global_hotkey`, `update_check`.
`PlatformCapabilities::MACOS` has all `true` and `PlatformCapabilities::LINUX` all `false`.
`PlatformCapabilities::current()` picks one by `cfg(target_os)`. UI models in `core` take it as an
input, so the hiding is unit-tested on any OS. Settings rows, popover and tray items, and the
first-run steps for those five features are not built when the flag is `false`. On Linux the Helper
keeps the command set. A kill-switch request (`KillSwitchOff`, or a `Connect` asking to arm) gets
`Refused`, using an existing `UnavailableReason` or a new variant added with a `PROTOCOL_VERSION`
bump. Task 053 decides which and says so in its doc.

### Target-gating rules (every Linux task; NFR-PLAT-004)

- Linux code only under `#[cfg(target_os = "linux")]`, in `platform/` modules (app.md's rule for
  macOS, mirrored). `core` stays OS-free apart from `PlatformCapabilities::current()`.
- Linux-only crates only under `[target.'cfg(target_os = "linux")'.dependencies]`.
  `cargo tree --target aarch64-apple-darwin` (and `x86_64-apple-darwin`) shows none of them.
- macOS files keep their content: XPC, Keychain, pf, `packaging/*.sh`, `release.yml`'s macOS jobs,
  the cask and `brew-lock.txt` change only where task 051 moves code behind a port.
  The macOS `make check` stays the required gate.

### Hostile shapes task 053 must refuse (each a test)

1. A peer with another uid: refused at `accept` (`SO_PEERCRED`), and per read.
2. A peer that connects then forks: same uid, allowed by design (Known limit 1). A peer that
   connects then passes the fd to another uid (`SCM_RIGHTS`, or an exec of a setuid program):
   refused at that process's first read.
3. A read with no `SCM_CREDENTIALS`, two of them, or `MSG_CTRUNC`: refused.
4. An unknown command (`KNOWN_REQUESTS`, default branch): `UnknownRequest`.
5. A wrong `Hello` version: `UnsupportedVersion`.
6. An oversize frame (length prefix > 64 KiB) or length 0: refused before allocation (`FrameLen`).
7. A Profile field carrying a path or an extra argument (for example `--script=…`, `-s …`, a
   leading `-`, a newline): refused by 001's validated types. argv is built only by `args::build`.
8. openconnect, the vpnc-script or the wrapper replaced by a symlink, made group- or
   world-writable, hard-linked, not root-owned, or any parent directory so: refused by the pin check.
9. Missing `--allowed-uid`: every connection refused, nothing served.

### Known limits

1. Any process running as the allowed uid is trusted. It can run `Connect` with a Profile it
   chose, and with that change routes and DNS system-wide. Linux offers no per-binary identity a
   root daemon can check without a race (`/proc/<pid>/exe` is racy, and same-uid code can also
   change the Agent's own files or environment). The macOS dev build has the same trust.
2. Root can always talk to the Helper, or replace it. Out of scope, as on macOS.
3. The DNS path under the hardened unit was not exercised (the fixture pushes no DNS). Task 053
   checks it.
4. The prototype ran on arm64 (Kiri on Apple silicon), not x86_64. Nothing above depends on the
   architecture. Task 054's x86_64 CI and 053's acceptance run on x86_64 cover it.
