//! The OpenConnect UI Helper.
//!
//! Listens on its XPC Mach service `<bundle id>.helper` (task 030.01, ADR 0012), checks every
//! message's sender UID (its audit token) and, in a team-id build, the peer's code signature
//! (libxpc's code-signing requirement, task 030's requirement text); a dev build also listens on
//! its Unix socket until task 030.02 (what it serves: [`server::transports`]). It answers the
//! fixed command set of
//! `ocui_core::ipc` (`Hello`, then `Ping`, `Connect`, `Disconnect`, `Status`, `Subscribe`,
//! `ProbeFingerprint`, `Suspend`, `Kick`, `ProvideOtp`, `KillSwitchOff`). It spawns three
//! programs: the root-owned openconnect copy (task 031: after its copy check, with `--version`
//! inside [`verify`], and for `Connect`
//! and `ProbeFingerprint` (task 013) with the argv of `ocui_core::openconnect::args`, after
//! `verify` passes), `/sbin/pfctl` with a `PfCommand` argv, and `/usr/sbin/sysctl -n
//! kern.bootsessionuuid` (task 032, [`killswitch`]).
//!
//! `helper --install-openconnect <dir>` (task 031, [`install_openconnect`]) is a one-shot mode:
//! it writes the root-owned openconnect copy and exits, before any socket or log setup.

#[forbid(unsafe_code)]
pub mod cli;
#[forbid(unsafe_code)]
pub mod killswitch;
mod platform;
#[forbid(unsafe_code)]
pub mod server;
#[forbid(unsafe_code)]
pub mod tunnel;

pub use platform::openconnect::{Verified, VerifyError, verify};

use std::io;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use ocui_core::ipc::{
    BUILD_SIGNATURE_POLICY, PeerPolicy, SIGNATURE_CHECK_TIMEOUT, SignaturePolicy, SocketPath,
    TeamId, Version,
};
use ocui_core::logging::{FileSpec, LogLevel, Sink};
use server::signature::{PeerVerifier, SignatureCheck};

/// The one-shot install mode (`--install-openconnect`, task 031): `None` when the flag is
/// absent (the daemon runs). Otherwise the exit status after writing one line: `0` with
/// `helper: openconnect copy installed (<n> files)` on stdout; `1` with `helper: <reason>` on
/// stderr when the install refused or failed; `2` with `helper: --install-openconnect must run
/// as root` when the effective uid is not 0 (in a debug build, `--test-install-root <dir>`
/// installs under `<dir>` with the euid and egid as owner instead, without root).
#[must_use]
pub fn install_openconnect(cli: &cli::Cli) -> Option<u8> {
    use std::io::Write as _;
    let src = cli.install_openconnect.as_deref()?;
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
/// serves ([`server::transports`] over this build's [`BUILD_SIGNATURE_POLICY`] and the flags);
/// when XPC is planned with a code requirement, tries it once on a throwaway connection
/// (non-zero status → refused, before anything listens). A team-id build stops there: it creates
/// no socket directory and binds no socket. A dev build then builds the socket's signature check
/// (it logs `signature check disabled: dev build` once); then, on the default socket path only
/// (no `--socket`), creates or checks its directory ([`server::socket_dir::ensure`]); then
/// prepares, binds and chowns the socket; then, on the default path, checks the directory is
/// unchanged. A refusal at any step leaves nothing bound.
///
/// # Errors
/// An unreadable console user, a refused allowed uid, a refused flag combination, a code
/// requirement libxpc refuses, a refused socket directory, or a socket path the stale-socket rule
/// refuses.
pub fn start(
    cli: &cli::Cli,
    console_uid: impl FnOnce() -> io::Result<u32>,
) -> Result<server::Bound> {
    start_with(
        cli,
        console_uid,
        platform::euid(),
        &SocketPath::production(),
        BUILD_SIGNATURE_POLICY,
        platform::codesign::shared_verifier,
    )
}

/// The signature check of `policy`: `DevBuild` → `Disabled`, after the one
/// `signature check disabled: dev build` line; `Enforced(team)` → `make_verifier(team)` under
/// [`SIGNATURE_CHECK_TIMEOUT`].
///
/// # Errors
/// `cannot build the code requirement: …` when `make_verifier` fails.
fn signature_check(
    policy: SignaturePolicy,
    make_verifier: impl FnOnce(TeamId) -> Result<Arc<dyn PeerVerifier>>,
) -> Result<SignatureCheck> {
    match policy {
        SignaturePolicy::DevBuild => {
            tracing::warn!(
                event = "signature_check_disabled",
                "signature check disabled: dev build"
            );
            Ok(SignatureCheck::Disabled)
        }
        SignaturePolicy::Enforced(team) => {
            let verifier = make_verifier(team)
                .map_err(|e| anyhow!("cannot build the code requirement: {e}"))?;
            Ok(SignatureCheck::enforced(verifier, SIGNATURE_CHECK_TIMEOUT))
        }
    }
}

/// [`start`] with the effective uid, the default socket path, the signature policy and the
/// verifier factory passed in (tests use a temp path, a stand-in euid, a test team and fakes).
fn start_with(
    cli: &cli::Cli,
    console_uid: impl FnOnce() -> io::Result<u32>,
    euid: u32,
    default_socket: &SocketPath,
    policy: SignaturePolicy,
    make_verifier: impl FnOnce(TeamId) -> Result<Arc<dyn PeerVerifier>>,
) -> Result<server::Bound> {
    let allowed_uid = resolve_allowed_uid(cli.allowed_uid, console_uid)?;
    let version = helper_version()?;
    let plan = server::transports(
        policy,
        cli.socket.as_ref(),
        cli.test_mach_service(),
        cli.test_peer_requirement(),
    )?;
    let (socket_plan, xpc) = match plan {
        server::Transports::TeamId { xpc } => {
            probe_requirement(&xpc.check)?;
            let settings = server::Settings {
                policy: PeerPolicy { allowed_uid },
                signature: SignatureCheck::Disabled,
                version,
                read_timeout: cli.read_timeout(),
            };
            return Ok(server::Bound::xpc_only(xpc, settings).with_tunnel(
                tunnel_config(cli, euid)
                    .with_kill_switch(killswitch::spawn(&kill_switch_config(cli, euid))),
            ));
        }
        server::Transports::Dev { socket, xpc } => {
            if let Some(plan) = &xpc {
                probe_requirement(&plan.check)?;
            }
            (socket, xpc)
        }
    };
    let signature = signature_check(policy, make_verifier)?;
    let bind = |socket: &SocketPath| {
        server::listener::bind(
            socket,
            allowed_uid,
            euid,
            version,
            cli.read_timeout(),
            signature.clone(),
        )
        .map(|bound| {
            bound.with_tunnel(
                tunnel_config(cli, euid)
                    .with_kill_switch(killswitch::spawn(&kill_switch_config(cli, euid))),
            )
        })
        .with_context(|| format!("cannot listen on {socket}"))
    };
    if let server::SocketPlan::Given(socket) = &socket_plan {
        return bind(socket).map(|b| b.with_xpc(xpc));
    }
    let dir = default_socket
        .as_path()
        .parent()
        .ok_or_else(|| anyhow!("the socket path {default_socket} has no directory"))?;
    let guard = server::socket_dir::ensure(dir, euid)?;
    let bound = bind(default_socket)?;
    if let Err(e) = guard.verify_unchanged(dir) {
        bound.discard();
        return Err(e.into());
    }
    Ok(bound.with_xpc(xpc))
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
    use std::fs;
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt, symlink};
    use std::path::{Path, PathBuf};

    fn me() -> u32 {
        nix::unistd::getuid().as_raw()
    }

    const DEV: SignaturePolicy = SignaturePolicy::DevBuild;

    /// The verifier factory of a dev build: never called.
    fn no_verifier(_: TeamId) -> Result<Arc<dyn PeerVerifier>> {
        panic!("a dev build builds no verifier")
    }

    fn cli_without_socket() -> cli::Cli {
        cli::Cli::try_parse_from(["helper", "--allowed-uid", &me().to_string()]).unwrap()
    }

    /// `<tmp>/ocui/helper.sock`: `<tmp>` stands in for `/var/run`.
    fn managed(tmp: &tempfile::TempDir) -> (PathBuf, SocketPath) {
        let dir = tmp.path().join("ocui");
        let socket = dir.join("helper.sock").as_os_str().try_into().unwrap();
        (dir, socket)
    }

    fn sockets_under(root: &Path) -> usize {
        let mut n = 0;
        for entry in fs::read_dir(root).unwrap() {
            let entry = entry.unwrap();
            let meta = fs::symlink_metadata(entry.path()).unwrap();
            if meta.file_type().is_socket() {
                n += 1;
            } else if meta.is_dir() {
                n += sockets_under(&entry.path());
            }
        }
        n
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

    #[test]
    fn start_managed_creates_dir_and_serves() {
        let tmp = tempfile::tempdir().unwrap();
        let (dir, socket) = managed(&tmp);
        let bound = start_with(
            &cli_without_socket(),
            || panic!("not read"),
            me(),
            &socket,
            DEV,
            no_verifier,
        )
        .unwrap();
        let dir_meta = fs::symlink_metadata(&dir).unwrap();
        assert!(dir_meta.is_dir());
        assert_eq!(dir_meta.mode() & 0o7777, 0o755);
        assert_eq!(dir_meta.uid(), me());
        let meta = fs::symlink_metadata(socket.as_path()).unwrap();
        assert!(meta.file_type().is_socket());
        assert_eq!(meta.uid(), me());
        assert_eq!(meta.mode() & 0o777, 0o600);
        std::os::unix::net::UnixStream::connect(socket.as_path()).unwrap();
        bound.discard();
        assert!(!socket.as_path().exists(), "discard removes the socket");
    }

    #[test]
    fn start_fixes_mode_of_own_dir() {
        for mode in [0o700, 0o777, 0o1755] {
            let tmp = tempfile::tempdir().unwrap();
            let (dir, socket) = managed(&tmp);
            fs::create_dir(&dir).unwrap();
            fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap();
            let bound = start_with(
                &cli_without_socket(),
                || panic!("not read"),
                me(),
                &socket,
                DEV,
                no_verifier,
            )
            .unwrap();
            assert_eq!(
                fs::metadata(&dir).unwrap().mode() & 0o7777,
                0o755,
                "{mode:o}"
            );
            bound.discard();
        }
    }

    /// Each refused directory shape: `Err` with its exact message, no socket anywhere under the
    /// temp root, the shape unchanged.
    #[test]
    fn start_refuses_each_socket_dir_shape() {
        type Plant = fn(&Path, &Path);
        let other = me() + 1;
        let tmp_before = Path::new("/tmp/helper.sock").exists();
        let shapes: [(&str, Plant, u32, &str); 6] = [
            (
                "symlink to a dir",
                |root, dir| {
                    fs::create_dir(root.join("target")).unwrap();
                    symlink(root.join("target"), dir).unwrap();
                },
                me(),
                "is a symlink",
            ),
            (
                "symlink to /tmp",
                |_, dir| symlink("/tmp", dir).unwrap(),
                me(),
                "is a symlink",
            ),
            (
                "regular file",
                |_, dir| fs::write(dir, b"keep").unwrap(),
                me(),
                "is not a directory",
            ),
            (
                "fifo",
                |_, dir| {
                    nix::unistd::mkfifo(dir, nix::sys::stat::Mode::from_bits_truncate(0o600))
                        .unwrap();
                },
                me(),
                "is not a directory",
            ),
            (
                "dir owned by another uid",
                |_, dir| {
                    fs::create_dir(dir).unwrap();
                    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
                },
                other,
                "is owned by uid",
            ),
            (
                "0777 dir owned by another uid",
                |_, dir| {
                    fs::create_dir(dir).unwrap();
                    fs::set_permissions(dir, fs::Permissions::from_mode(0o777)).unwrap();
                },
                other,
                "is owned by uid",
            ),
        ];
        for (name, plant, euid, want) in shapes {
            let tmp = tempfile::tempdir().unwrap();
            let (dir, socket) = managed(&tmp);
            plant(tmp.path(), &dir);
            let before = fs::symlink_metadata(&dir).unwrap();
            let err = start_with(
                &cli_without_socket(),
                || panic!("not read"),
                euid,
                &socket,
                DEV,
                no_verifier,
            )
            .unwrap_err();
            let msg = err.to_string();
            assert!(
                msg.starts_with(&format!("socket directory {} {want}", dir.display())),
                "{name}: {msg}"
            );
            if euid == other {
                assert_eq!(
                    msg,
                    format!(
                        "socket directory {} is owned by uid {}, not {other}",
                        dir.display(),
                        me()
                    )
                );
            }
            assert_eq!(sockets_under(tmp.path()), 0, "{name}: a socket was bound");
            let after = fs::symlink_metadata(&dir).unwrap();
            assert_eq!(
                (after.mode(), after.ino(), after.uid(), after.gid()),
                (before.mode(), before.ino(), before.uid(), before.gid()),
                "{name}: the shape changed"
            );
        }
        assert_eq!(
            Path::new("/tmp/helper.sock").exists(),
            tmp_before,
            "nothing bound in /tmp"
        );
    }

    #[test]
    fn given_socket_leaves_parent_dir_alone() {
        let tmp = tempfile::tempdir().unwrap();
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let given = tmp.path().join("h.sock");
        let unused = tempfile::tempdir().unwrap();
        let (managed_dir, managed_socket) = managed(&unused);
        let cli = cli::Cli::try_parse_from([
            "helper",
            "--socket",
            given.to_str().unwrap(),
            "--allowed-uid",
            &me().to_string(),
        ])
        .unwrap();
        let bound = start_with(
            &cli,
            || panic!("not read"),
            me(),
            &managed_socket,
            DEV,
            no_verifier,
        )
        .unwrap();
        assert_eq!(fs::metadata(tmp.path()).unwrap().mode() & 0o7777, 0o700);
        assert!(
            !managed_dir.exists(),
            "the default directory is not created"
        );
        bound.discard();
    }

    /// T12 (AC 4): a team-id start plans XPC on the production name, creates no socket
    /// directory and binds nothing; with `--socket` it is refused and creates nothing.
    #[test]
    fn team_id_start_creates_no_socket_dir_and_binds_nothing() {
        let team = SignaturePolicy::Enforced(TeamId::parse("TESTTEAM01").unwrap());
        let tmp = tempfile::tempdir().unwrap();
        let (dir, socket) = managed(&tmp);
        let bound = start_with(
            &cli_without_socket(),
            || panic!("not read"),
            me(),
            &socket,
            team,
            no_verifier,
        )
        .unwrap();
        assert!(!bound.has_socket());
        let xpc = bound.xpc().unwrap();
        assert_eq!(xpc.name.as_str(), ocui_core::ipc::MACH_SERVICE_NAME);
        assert!(matches!(
            xpc.check,
            server::xpc::XpcPeerCheck::Requirement(_)
        ));
        assert!(!dir.exists(), "no socket directory");
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
        assert_eq!(sockets_under(tmp.path()), 0);
    }

    /// T12 (AC 4, TR2): `--socket` in a team-id build is refused before anything is created.
    #[test]
    fn team_id_start_with_socket_flag_is_refused() {
        let team = SignaturePolicy::Enforced(TeamId::parse("TESTTEAM01").unwrap());
        let tmp = tempfile::tempdir().unwrap();
        let (_, socket) = managed(&tmp);
        let given = tmp.path().join("given.sock");
        let cli = cli::Cli::try_parse_from([
            "helper",
            "--socket",
            given.to_str().unwrap(),
            "--allowed-uid",
            &me().to_string(),
        ])
        .unwrap();
        let err = start_with(
            &cli,
            || panic!("not read"),
            me(),
            &socket,
            team,
            no_verifier,
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "a team-id build serves only the XPC Mach service"
        );
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }

    /// T10 (D3, in-process): a dev build given an XPC listener and a requirement libxpc refuses
    /// stops before anything is bound.
    #[cfg(debug_assertions)]
    #[test]
    fn invalid_test_requirement_is_refused_before_bind() {
        let tmp = tempfile::tempdir().unwrap();
        let (_, socket) = managed(&tmp);
        let given = tmp.path().join("given.sock");
        let cli = cli::Cli::try_parse_from([
            "helper",
            "--socket",
            given.to_str().unwrap(),
            "--test-mach-service",
            "dev.ofsazib.openconnect-ui.test.t10",
            "--test-peer-requirement",
            "not ((( valid",
            "--allowed-uid",
            &me().to_string(),
        ])
        .unwrap();
        let err =
            start_with(&cli, || panic!("not read"), me(), &socket, DEV, no_verifier).unwrap_err();
        assert_eq!(
            err.to_string(),
            "cannot use the code requirement: status 22"
        );
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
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
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("h.sock");
        let cli =
            cli::Cli::try_parse_from(["helper", "--socket", socket.to_str().unwrap()]).unwrap();
        let err = start(&cli, || {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        })
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "cannot read the console user (/dev/console): PermissionDenied; pass --allowed-uid"
        );
        assert!(!socket.exists(), "nothing may be bound");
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
