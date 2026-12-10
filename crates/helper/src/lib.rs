//! The OpenConnect UI Helper.
//!
//! Listens only on its XPC Mach service `<bundle id>.helper` (task 030.01, ADR 0012; the Unix
//! socket is gone since task 030.02), checks every message's sender UID (its audit token) and, in
//! a team-id build, the peer's code signature (libxpc's code-signing requirement, task 030's
//! requirement text; what it serves: [`server::xpc_plan`]). It answers the fixed command set of
//! `ocui_core::ipc` (`Hello`, then `Ping`, `Connect`, `Disconnect`, `Status`, `Subscribe`,
//! `ProbeFingerprint`, `Suspend`, `Kick`, `ProvideOtp`, `KillSwitchOff`). It spawns four
//! programs: the root-owned openconnect copy (task 031: after its copy check, with `--version`
//! inside [`verify`], and for `Connect`
//! and `ProbeFingerprint` (task 013) with the argv of `ocui_core::openconnect::args`, after
//! `verify` passes), `/sbin/pfctl` with a `PfCommand` argv, `/usr/sbin/sysctl -n
//! kern.bootsessionuuid` (task 032, [`killswitch`]) and `/bin/launchctl bootout
//! system/<bundle id>.helper` (task 029.01, the self-removal's last step).
//!
//! The self-check (task 029.01, [`self_check`]): as root (or under the debug-only
//! `--test-self-check-root`) the Helper checks, after `ready`, whether the app it was installed
//! from still exists, and removes itself once it has found no copy for 24 h; its own timer is
//! the only trigger.
//!
//! `helper --install-openconnect <dir>` (task 031, [`install_openconnect`]) is a one-shot mode:
//! it writes the root-owned openconnect copy and exits, before any XPC or log setup.

#[forbid(unsafe_code)]
pub mod cli;
#[forbid(unsafe_code)]
pub mod killswitch;
mod platform;
#[forbid(unsafe_code)]
pub mod self_check;
#[forbid(unsafe_code)]
pub mod server;
#[forbid(unsafe_code)]
pub mod tunnel;

pub use platform::openconnect::{Verified, VerifyError, verify};

use std::io;

use anyhow::{Result, anyhow, bail};
use ocui_core::ipc::{BUILD_SIGNATURE_POLICY, PeerPolicy, SignaturePolicy, Version};
use ocui_core::logging::{FileSpec, LogLevel, Sink};

/// The one-shot install mode (`--install-openconnect`, task 031): `None` when the flag is
/// absent (the daemon runs). Otherwise the exit status after writing one line: `0` with
/// `helper: openconnect copy installed (<n> files)` on stdout; `1` with `helper: <reason>` on
/// stderr when the install refused or failed (also `helper: not supported on this OS yet` on an
/// OS without a Helper adapter, Linux, before any other step; task 051); `2` with `helper: --install-openconnect must run
/// as root` when the effective uid is not 0 (in a debug build, `--test-install-root <dir>`
/// installs under `<dir>` with the euid and egid as owner instead, without root).
#[must_use]
pub fn install_openconnect(cli: &cli::Cli) -> Option<u8> {
    use std::io::Write as _;
    let src = cli.install_openconnect.as_deref()?;
    // Task 051: no install on an OS without a Helper adapter (Linux), before any file step.
    if let Err(e) = platform::serve_supported() {
        let _ = writeln!(io::stderr(), "helper: {e}");
        return Some(1);
    }
    let target = install_target(cli);
    let Some((root, owner)) = target else {
        let _ = writeln!(
            io::stderr(),
            "helper: --install-openconnect must run as root"
        );
        return Some(2);
    };
    match platform::copy_install::install_copy(src, &root, owner) {
        Ok(n) => {
            let _ = writeln!(
                io::stdout(),
                "helper: openconnect copy installed ({n} files)"
            );
            Some(0)
        }
        Err(e) => {
            let _ = writeln!(io::stderr(), "helper: {e}");
            Some(1)
        }
    }
}

/// Where and as whom the install writes: `/` and root:wheel as root; in a debug build
/// `--test-install-root` and the euid / egid; else `None` (not root).
fn install_target(
    cli: &cli::Cli,
) -> Option<(std::path::PathBuf, ocui_core::openconnect::copy::Expect)> {
    #[cfg(debug_assertions)]
    if let Some(root) = cli.test_install_root.clone() {
        let owner = ocui_core::openconnect::copy::Expect {
            uid: platform::euid(),
            gid: nix::unistd::getegid().as_raw(),
        };
        return Some((root, owner));
    }
    #[cfg(not(debug_assertions))]
    let _ = cli;
    platform::is_root().then(|| {
        (
            std::path::PathBuf::from("/"),
            ocui_core::openconnect::copy::Expect::ROOT,
        )
    })
}

/// The Helper's version, sent in `Pong`.
///
/// # Errors
/// When the crate version is not `major.minor.patch`.
pub fn helper_version() -> Result<Version> {
    env!("CARGO_PKG_VERSION")
        .parse()
        .map_err(|_| anyhow!("the helper's crate version is not major.minor.patch"))
}

/// The UID allowed to connect: the `--allowed-uid` flag, else the console user from
/// `console_uid`. Uid 4294967295 is refused from either source: it is `(uid_t)-1`, which
/// `chown` reads as "leave the owner unchanged".
///
/// # Errors
/// When the flag is absent and the console user can't be read, or the uid is 4294967295.
pub fn resolve_allowed_uid(
    flag: Option<u32>,
    console_uid: impl FnOnce() -> io::Result<u32>,
) -> Result<u32> {
    let uid = match flag {
        Some(uid) => uid,
        None => console_uid().map_err(|e| {
            anyhow!(
                "cannot read the console user (/dev/console): {:?}; pass --allowed-uid",
                e.kind()
            )
        })?,
    };
    if uid == u32::MAX {
        bail!("the allowed uid 4294967295 is (uid_t)-1, which chown ignores");
    }
    Ok(uid)
}

/// Starts the Helper from parsed flags: resolves the allowed UID first; then decides what it
/// serves ([`server::xpc_plan`] over this build's [`BUILD_SIGNATURE_POLICY`] and the flags);
/// when the plan has a code requirement, tries it once on a throwaway connection (non-zero status
/// → refused, before anything listens); a dev build then logs `signature check disabled: dev
/// build` once. It creates no directory and binds no socket (task 030.02).
///
/// # Errors
/// An OS without a Helper adapter (`not supported on this OS yet`, Linux; task 051), an
/// unreadable console user, a refused allowed uid, or a code requirement libxpc refuses.
pub fn start(
    cli: &cli::Cli,
    console_uid: impl FnOnce() -> io::Result<u32>,
) -> Result<server::Bound> {
    // Task 051: an OS without a Helper adapter (Linux) stops here, before the allowed uid, the
    // plan, the kill switch or the self-check are built.
    platform::serve_supported()?;
    start_with(cli, console_uid, platform::euid(), BUILD_SIGNATURE_POLICY)
}

/// [`start`] with the effective uid and the signature policy passed in (tests use a stand-in
/// euid and a test team).
fn start_with(
    cli: &cli::Cli,
    console_uid: impl FnOnce() -> io::Result<u32>,
    euid: u32,
    policy: SignaturePolicy,
) -> Result<server::Bound> {
    let allowed_uid = resolve_allowed_uid(cli.allowed_uid, console_uid)?;
    let version = helper_version()?;
    let plan = server::xpc_plan(policy, cli.test_mach_service(), cli.test_peer_requirement());
    probe_requirement(&plan.check)?;
    if policy == SignaturePolicy::DevBuild {
        tracing::warn!(
            event = "signature_check_disabled",
            "signature check disabled: dev build"
        );
    }
    let settings = server::Settings {
        policy: PeerPolicy { allowed_uid },
        version,
        read_timeout: cli.read_timeout(),
        peers: std::sync::Arc::default(),
    };
    Ok(server::Bound::new(plan, settings)
        .with_tunnel(
            tunnel_config(cli, euid)
                .with_kill_switch(killswitch::spawn(&kill_switch_config(cli, euid))),
        )
        .with_self_check(self_check_config(cli, euid)))
}

/// The self-check's config (task 029.01): in a debug build `--test-self-check-root`'s root with
/// `euid` as the owner; else `Production` when `euid` is 0; else `Disabled(NotRoot)`.
#[cfg_attr(
    not(debug_assertions),
    allow(unused_variables, reason = "cli is read only by the debug-build flag")
)]
fn self_check_config(cli: &cli::Cli, euid: u32) -> self_check::SelfCheckConfig {
    #[cfg(debug_assertions)]
    if let Some(root) = cli.test_self_check_root.clone() {
        return self_check::SelfCheckConfig::Test { root, owner: euid };
    }
    if euid == 0 {
        self_check::SelfCheckConfig::Production
    } else {
        self_check::SelfCheckConfig::Disabled(ocui_core::self_removal::Refusal::NotRoot)
    }
}

/// D3: tries a `Requirement` check's text once on a throwaway connection, so a text libxpc
/// refuses stops the start (libxpc would otherwise serve the connection unchecked).
///
/// # Errors
/// `cannot use the code requirement: status <rc>`.
fn probe_requirement(check: &server::xpc::XpcPeerCheck) -> Result<()> {
    if let server::xpc::XpcPeerCheck::Requirement(text) = check {
        platform::xpc::check_requirement(text)
            .map_err(|rc| anyhow!("cannot use the code requirement: status {rc}"))?;
    }
    Ok(())
}

/// The Tunnel config: the production copy, or in a debug build `--test-openconnect-dir`'s
/// copy root with `euid` (and the egid) as the required owner and `--test-version-deadline-secs`'s deadline
/// (else [`VERSION_DEADLINE`](ocui_core::openconnect::VERSION_DEADLINE)).
#[cfg_attr(
    not(debug_assertions),
    allow(unused_variables, reason = "euid is read only by the debug-build flag")
)]
fn tunnel_config(cli: &cli::Cli, euid: u32) -> tunnel::TunnelConfig {
    #[cfg(debug_assertions)]
    if let Some(dir) = cli.test_openconnect_dir.clone() {
        let deadline = version_deadline(cli);
        return tunnel::TunnelConfig::new(
            std::sync::Arc::new(move || platform::openconnect::verify_in(&dir, euid, deadline)),
            tunnel::TeardownTimers::PRODUCTION,
        );
    }
    tunnel::TunnelConfig::production()
}

/// The kill switch's config (task 032): in a debug build `--test-killswitch-dir`'s directory
/// with `euid` as the owner; else `Production` when `euid` is 0; else `Unavailable`.
#[cfg_attr(
    not(debug_assertions),
    allow(unused_variables, reason = "cli is read only by the debug-build flag")
)]
fn kill_switch_config(cli: &cli::Cli, euid: u32) -> killswitch::KillSwitchConfig {
    #[cfg(debug_assertions)]
    if let Some(dir) = cli.test_killswitch_dir.clone() {
        return killswitch::KillSwitchConfig::Test { dir, owner: euid };
    }
    if euid == 0 {
        killswitch::KillSwitchConfig::Production
    } else {
        killswitch::KillSwitchConfig::Unavailable
    }
}

/// The `--version` deadline of `--test-openconnect-dir`'s verify: `--test-version-deadline-secs`,
/// else [`VERSION_DEADLINE`](ocui_core::openconnect::VERSION_DEADLINE). Debug builds only.
#[cfg(debug_assertions)]
fn version_deadline(cli: &cli::Cli) -> std::time::Duration {
    cli.test_version_deadline_secs.map_or(
        ocui_core::openconnect::VERSION_DEADLINE,
        std::time::Duration::from_secs,
    )
}

/// The real console-user lookup (macOS: owner of `/dev/console`).
///
/// # Errors
/// When `/dev/console` can't be read.
pub fn console_uid() -> io::Result<u32> {
    platform::console_uid()
}

/// Whether the Helper runs as root (effective UID 0).
#[must_use]
pub fn is_root() -> bool {
    platform::is_root()
}

/// The Helper's log sink: its rolling files under `/Library/Logs/<bundle id>/` when it runs as
/// root, else stderr only.
#[must_use]
pub fn log_sink(is_root: bool) -> Sink {
    if is_root {
        Sink::File(FileSpec::helper_root())
    } else {
        Sink::Stderr
    }
}

/// The start-up lines: `started` (info) and the level in use (debug). They carry no path.
pub fn log_startup(level: LogLevel) {
    tracing::info!(
        event = "started",
        binary = "helper",
        version = env!("CARGO_PKG_VERSION")
    );
    tracing::debug!(event = "log_level", level = %level);
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use super::*;
    use clap::Parser;
    use ocui_core::ipc::TeamId;
    use std::path::PathBuf;

    fn me() -> u32 {
        nix::unistd::getuid().as_raw()
    }

    const DEV: SignaturePolicy = SignaturePolicy::DevBuild;

    fn cli_plain() -> cli::Cli {
        cli::Cli::try_parse_from(["helper", "--allowed-uid", &me().to_string()]).unwrap()
    }

    /// T43 (task 032, D13): the kill switch is `Unavailable` for a non-root Helper without the
    /// test flag, `Production` as root, `Test` with the flag.
    #[test]
    fn non_root_without_flag_has_no_kill_switch() {
        let plain = cli::Cli::try_parse_from(["helper"]).unwrap();
        assert_eq!(
            kill_switch_config(&plain, 501),
            killswitch::KillSwitchConfig::Unavailable
        );
        assert_eq!(
            kill_switch_config(&plain, 0),
            killswitch::KillSwitchConfig::Production
        );
        #[cfg(debug_assertions)]
        {
            let flagged =
                cli::Cli::try_parse_from(["helper", "--test-killswitch-dir", "/tmp/k"]).unwrap();
            assert_eq!(
                kill_switch_config(&flagged, 501),
                killswitch::KillSwitchConfig::Test {
                    dir: PathBuf::from("/tmp/k"),
                    owner: 501
                }
            );
        }
    }

    /// Task 029.01 SC `non_root_without_the_flag_is_disabled` (AC5): no flag and not root →
    /// `Disabled(NotRoot)`; root → `Production`; the debug flag → `Test` with the euid.
    #[test]
    fn self_check_config_per_euid_and_flag() {
        use self_check::SelfCheckConfig;
        let plain = cli::Cli::try_parse_from(["helper"]).unwrap();
        assert_eq!(
            self_check_config(&plain, 501),
            SelfCheckConfig::Disabled(ocui_core::self_removal::Refusal::NotRoot)
        );
        assert_eq!(self_check_config(&plain, 0), SelfCheckConfig::Production);
        #[cfg(debug_assertions)]
        {
            let flagged =
                cli::Cli::try_parse_from(["helper", "--test-self-check-root", "/tmp/r"]).unwrap();
            assert_eq!(
                self_check_config(&flagged, 501),
                SelfCheckConfig::Test {
                    root: PathBuf::from("/tmp/r"),
                    owner: 501
                }
            );
        }
    }

    /// T5 (task 005.01): `--test-openconnect-dir`'s verify uses the 5 s production deadline unless
    /// `--test-version-deadline-secs` is given.
    #[cfg(debug_assertions)]
    #[test]
    fn tunnel_config_deadline() {
        let parse = |extra: &[&str]| {
            let mut argv = vec!["helper", "--test-openconnect-dir", "/tmp/p"];
            argv.extend_from_slice(extra);
            cli::Cli::try_parse_from(argv).unwrap()
        };
        assert_eq!(
            version_deadline(&parse(&[])),
            ocui_core::openconnect::VERSION_DEADLINE
        );
        assert_eq!(
            version_deadline(&parse(&[])),
            std::time::Duration::from_secs(5)
        );
        assert_eq!(
            version_deadline(&parse(&["--test-version-deadline-secs", "60"])),
            std::time::Duration::from_secs(60)
        );
    }

    #[test]
    fn allowed_uid_u32_max_is_refused() {
        let want = "the allowed uid 4294967295 is (uid_t)-1, which chown ignores";
        let err = resolve_allowed_uid(Some(u32::MAX), || panic!("not read")).unwrap_err();
        assert_eq!(err.to_string(), want);
        let err = resolve_allowed_uid(None, || Ok(u32::MAX)).unwrap_err();
        assert_eq!(err.to_string(), want);
        assert_eq!(
            resolve_allowed_uid(Some(u32::MAX - 1), || panic!("not read")).unwrap(),
            u32::MAX - 1
        );
        assert_eq!(
            resolve_allowed_uid(Some(0), || panic!("not read")).unwrap(),
            0
        );
    }

    /// Task 030.02: a team-id start plans XPC on the production name with 030's requirement, a
    /// dev start the uid check only; neither has another transport (`Bound` holds only its plan).
    #[test]
    fn start_plans_xpc_for_each_policy() {
        let team = SignaturePolicy::Enforced(TeamId::parse("TESTTEAM01").unwrap());
        let bound = start_with(&cli_plain(), || panic!("not read"), me(), team).unwrap();
        assert_eq!(bound.xpc().name.as_str(), ocui_core::ipc::MACH_SERVICE_NAME);
        assert!(matches!(
            bound.xpc().check,
            server::xpc::XpcPeerCheck::Requirement(_)
        ));
        let bound = start_with(&cli_plain(), || panic!("not read"), me(), DEV).unwrap();
        assert_eq!(bound.xpc().check, server::xpc::XpcPeerCheck::UidOnly);
    }

    /// Task 030.02: a dev start logs `signature check disabled: dev build` once; a team-id start
    /// does not.
    #[test]
    fn dev_start_logs_signature_disabled_once() {
        let logs = ocui_test_support::capture_logs();
        let _ = start_with(&cli_plain(), || panic!("not read"), me(), DEV).unwrap();
        assert_eq!(
            logs.text()
                .matches("signature check disabled: dev build")
                .count(),
            1
        );
        let logs = ocui_test_support::capture_logs();
        let team = SignaturePolicy::Enforced(TeamId::parse("TESTTEAM01").unwrap());
        let _ = start_with(&cli_plain(), || panic!("not read"), me(), team).unwrap();
        assert!(!logs.text().contains("signature check disabled"));
    }

    /// T10 (D3, in-process): a requirement libxpc refuses stops the start.
    #[cfg(debug_assertions)]
    #[test]
    fn invalid_test_requirement_is_refused_before_listening() {
        let cli = cli::Cli::try_parse_from([
            "helper",
            "--test-mach-service",
            "dev.ofsazib.openconnect-ui.test.t10",
            "--test-peer-requirement",
            "not ((( valid",
            "--allowed-uid",
            &me().to_string(),
        ])
        .unwrap();
        let err = start_with(&cli, || panic!("not read"), me(), DEV).unwrap_err();
        assert_eq!(
            err.to_string(),
            "cannot use the code requirement: status 22"
        );
    }

    #[test]
    fn helper_version_is_the_crate_version() {
        assert_eq!(
            helper_version().unwrap().to_string(),
            env!("CARGO_PKG_VERSION")
        );
    }

    #[test]
    fn allowed_uid_flag_wins_over_the_console_user() {
        let uid = resolve_allowed_uid(Some(42), || panic!("console must not be read")).unwrap();
        assert_eq!(uid, 42);
        assert_eq!(resolve_allowed_uid(None, || Ok(501)).unwrap(), 501);
    }

    #[test]
    fn resolve_allowed_uid_refuses_when_console_unreadable() {
        let cli = cli::Cli::try_parse_from(["helper"]).unwrap();
        let err = start(&cli, || {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        })
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "cannot read the console user (/dev/console): PermissionDenied; pass --allowed-uid"
        );
    }

    #[test]
    fn log_sink_is_stderr_unless_root() {
        assert_eq!(log_sink(false), Sink::Stderr);
        assert_eq!(log_sink(true), Sink::File(FileSpec::helper_root()));
    }

    #[test]
    fn startup_lines_carry_no_path() {
        let logs = ocui_test_support::capture_logs();
        log_startup(LogLevel::Debug);
        let text = logs.text();
        assert!(
            text.contains("event=\"started\"") && text.contains("binary=\"helper\""),
            "{text}"
        );
        assert!(text.contains("event=\"log_level\" level=debug"), "{text}");
        assert!(!text.contains('/'), "{text}");
    }
}
