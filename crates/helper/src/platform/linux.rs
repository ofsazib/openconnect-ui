//! The Linux stubs of the Helper's platform module (task 051, ADR 0020): every item returns the
//! value of task 051's stub table (`Unsupported`, or the port's refusing value) and runs no
//! process and touches no file. No Linux behaviour yet: [`serve_supported`] refuses, so `start`
//! and `--install-openconnect` stop before any listener, kill-switch, self-check or install step
//! (task 053 adds the Linux transport). Compiled on Linux, and in macOS test builds so its tests
//! run in `make check`; it makes no OS call.

#![allow(
    clippy::unused_self,
    reason = "each stub keeps its macOS adapter's signature, so the shared callers compile on both"
)]

use std::io;

use ocui_core::Unsupported;

/// Linux: refused (no Helper transport yet).
///
/// # Errors
/// Always [`Unsupported`].
pub fn serve_supported() -> Result<(), Unsupported> {
    Err(Unsupported)
}

/// Linux: no console user (`Unsupported`).
///
/// # Errors
/// Always `io::ErrorKind::Unsupported`.
pub fn console_uid() -> io::Result<u32> {
    Err(io::ErrorKind::Unsupported.into())
}

/// The Helper's effective UID (POSIX; read only after the gate).
pub fn euid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

/// Linux: `false`, so the log sink is stderr and nothing root-only runs.
pub fn is_root() -> bool {
    false
}

/// The Linux stand-in for the libxpc listener: it serves nobody (the name `xpc` keeps the
/// `use crate::platform::xpc::…` lines of `server/` and `lib.rs` as they are).
pub mod xpc {
    use std::ffi::{CStr, CString};

    use ocui_core::ipc::{FrameTransport, Inbound, LinkClosed, MachServiceName, XpcErrorKind};

    /// Where a listener listens (the macOS shape; nothing listens on Linux).
    pub enum ListenOn<'a> {
        /// The Mach service `name`.
        Service(&'a MachServiceName),
    }

    /// A new peer connection. The stub never builds one (its field is private).
    pub struct NewPeer(());

    impl NewPeer {
        /// Returns a connection that sends nothing; `handler` is never called.
        pub fn serve(
            self,
            handler: impl Fn(&XpcConnRef<'_>, Inbound<'_>) + Send + Sync + 'static,
        ) -> XpcConnection {
            drop(handler);
            XpcConnection(())
        }
    }

    /// A connection seen from its handler (never handed out on Linux).
    pub struct XpcConnRef<'a>(std::marker::PhantomData<&'a ()>);

    impl XpcConnRef<'_> {
        /// Does nothing.
        pub fn cancel(&self) {}
    }

    /// An owned connection that sends nothing.
    #[derive(Debug)]
    pub struct XpcConnection(());

    impl FrameTransport for XpcConnection {
        fn send(&self, _frame: &[u8]) -> Result<(), LinkClosed> {
            Err(LinkClosed)
        }

        fn cancel(&self) {}
    }

    /// The listener: reports `Invalid` once and never accepts a peer.
    #[derive(Debug)]
    pub struct Listener(());

    impl Listener {
        /// Calls `on_error(XpcErrorKind::Invalid)` once; `on_peer` is never called.
        pub fn start(
            _on: &ListenOn<'_>,
            _requirement: Option<CString>,
            on_peer: impl Fn(NewPeer) + Send + Sync + 'static,
            on_error: impl Fn(XpcErrorKind) + Send + Sync + 'static,
        ) -> Listener {
            drop(on_peer);
            on_error(XpcErrorKind::Invalid);
            Listener(())
        }

        /// Does nothing.
        pub fn stop(&self) {}
    }

    /// Linux: every requirement is refused with status `-1`.
    ///
    /// # Errors
    /// Always `-1`.
    pub fn check_requirement(_requirement: &CStr) -> Result<(), i32> {
        Err(-1)
    }

    #[cfg(test)]
    pub(super) fn test_peer() -> NewPeer {
        NewPeer(())
    }

    #[cfg(test)]
    pub(super) fn test_conn_ref() -> XpcConnRef<'static> {
        XpcConnRef(std::marker::PhantomData)
    }
}

/// The Linux stand-in for the kill switch's platform (pfctl, sysctl and the state file run on
/// macOS only): no process runs, no file is touched.
pub(crate) mod pf {
    use std::io;
    use std::net::IpAddr;
    use std::path::PathBuf;
    use std::time::Instant;

    use ocui_core::killswitch::controller::ResolveFailed;
    use ocui_core::killswitch::{
        BootId, PfCommand, PfError, PfOps, PfOutput, Rules, StateRead, StateRecord,
    };

    use super::state_file::StateDir;

    /// The kill switch's platform on Linux (the macOS constructor's shape).
    #[derive(Debug)]
    pub(crate) struct PlatformOps(());

    impl PlatformOps {
        /// The arguments are dropped: nothing is run or read on Linux.
        pub(crate) fn new(_pfctl: PathBuf, _sysctl: PathBuf, _state: StateDir) -> Self {
            Self(())
        }
    }

    impl PfOps for PlatformOps {
        fn resolve(
            &mut self,
            _host: &str,
            _port: u16,
            _deadline: Instant,
        ) -> Result<Vec<IpAddr>, ResolveFailed> {
            Err(ResolveFailed)
        }

        fn lan_ifaces(&mut self, _deadline: Instant) -> Vec<(IpAddr, IpAddr)> {
            Vec::new()
        }

        fn pf(
            &mut self,
            _cmd: PfCommand,
            _stdin: Option<&Rules>,
            _deadline: Instant,
        ) -> Result<PfOutput, PfError> {
            Err(PfError::Spawn(io::ErrorKind::Unsupported))
        }

        fn read_state(&mut self) -> StateRead {
            StateRead::DirRefused
        }

        fn write_state(&mut self, _record: &StateRecord) -> io::Result<()> {
            Err(io::ErrorKind::Unsupported.into())
        }

        fn delete_state(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::Unsupported.into())
        }

        fn boot_id(&mut self, _deadline: Instant) -> Option<BootId> {
            None
        }

        fn now(&self) -> Instant {
            Instant::now()
        }
    }
}

/// The Linux stand-in for the kill switch's state directory: holds nothing.
pub(crate) mod state_file {
    use std::path::PathBuf;

    /// The state directory (the macOS constructor's shape; nothing is kept).
    #[derive(Debug)]
    pub(crate) struct StateDir(());

    impl StateDir {
        /// The arguments are dropped.
        pub(crate) fn new(_dir: PathBuf, _required_owner: u32) -> Self {
            Self(())
        }
    }
}

/// The Linux stand-in for the self-check's `installed-by.toml` record: refused, nothing read or
/// written.
pub(crate) mod installed_by {
    use std::io;
    use std::path::Path;

    use ocui_core::self_removal::{InstalledBy, Refusal};

    /// Linux: `Refusal::Missing` (the self-check stays disabled).
    pub(crate) fn read(_dir: &Path, _required_owner: u32) -> Result<InstalledBy, Refusal> {
        Err(Refusal::Missing)
    }

    /// Linux: refused (`Unsupported`), nothing removed.
    pub(crate) fn drop_record(_dir: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// Linux: refused (`Unsupported`), nothing written.
    pub(crate) fn write(
        _dir: &Path,
        _required_owner: u32,
        _record: &InstalledBy,
    ) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// The Linux stand-in for the self-removal's file steps and bootout: nothing runs.
pub(crate) mod removal {
    use std::io;
    use std::path::Path;

    use ocui_core::self_removal::{RemovalPaths, Target};

    /// How the file steps ended (the macOS shape).
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub(crate) struct RemovalReport {
        /// Targets left in place.
        pub left_in_place: usize,
        /// Targets whose delete failed.
        pub failed: usize,
        /// Where `go_on` stopped the steps.
        pub stopped_at: Option<Target>,
    }

    /// Linux: no step runs and `go_on` is never asked.
    pub(crate) fn remove_files(
        _paths: &RemovalPaths,
        _go_on: &mut dyn FnMut(Target) -> bool,
    ) -> RemovalReport {
        RemovalReport::default()
    }

    /// Linux: refused (`Unsupported`), nothing spawned.
    pub(crate) fn spawn_bootout(_launchctl: &Path, _label: &str) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// The Linux stand-in for the openconnect copy install: refused, nothing written.
pub(crate) mod copy_install {
    use std::path::Path;

    use ocui_core::openconnect::copy::Expect;

    /// Why the install failed on Linux (closed list of one).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
    pub enum InstallError {
        /// No Linux install yet.
        #[error("not supported on this OS yet")]
        Unsupported,
    }

    /// Linux: refused, nothing written under `root`.
    ///
    /// # Errors
    /// Always [`InstallError::Unsupported`].
    pub fn install_copy(_src: &Path, _root: &Path, _owner: Expect) -> Result<usize, InstallError> {
        Err(InstallError::Unsupported)
    }
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;
