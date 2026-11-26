//! The `make it` test client (task 016, ADR 0003): drives the installed Helper over IPC v2, as the
//! Agent would, against the ocserv container `scripts/it.sh` starts.
//!
//! Test-only and its own cargo workspace, so `make check` never builds it. `scripts/it.sh` runs
//! its unit tests and `tests/preflight_cli.rs` before any container starts, `it-preflight`
//! before and after the run, and `tests/scenarios.rs` (the eight scenarios) one at a time.

#![forbid(unsafe_code)]

pub mod client;
pub mod env;
#[cfg(test)]
pub(crate) mod fake_helper;
pub mod fixture;
pub mod host;
pub mod preflight;
pub mod scenario;
pub mod teardown;
