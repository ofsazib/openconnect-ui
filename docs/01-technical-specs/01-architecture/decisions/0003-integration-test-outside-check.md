# 3. ocserv integration test outside `make check`

- Status: accepted
- Date: 2026-11-25

## Context

Connect, reconnect and Session cookie reuse can only be proven against a real gateway, which needs
Docker (ocserv) and root (tun device); agents run `make check` unattended without either.

## Decision

`make it` runs the ocserv integration test separately; `make check` stays host-only and uses fakes
of the ports. A task that changes the Tunnel, IPC or Reconnect policy lists `make it` as a human
or CI step in its test plan.

## Consequences

- `check` stays fast and runnable by agents; real-gateway regressions surface only when `make it` runs.
- **Revisit trigger:** a CI runner with Docker and root on macOS becomes available.
