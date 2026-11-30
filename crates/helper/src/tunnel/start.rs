//! The start of a `Connect`: verify, build argv and the routing environment (task 025), spawn,
//! write the secret (task 006).

use std::sync::Arc;

use std::net::IpAddr;

use ocui_core::ipc::{Secret, UnavailableReason};
use ocui_core::killswitch::{ArmOutcome, KillSwitchError};
use ocui_core::openconnect::{AuthInput, OutputMode, ProfileEnv, Signal, args};
use ocui_core::profile::Profile;
use tokio::sync::{mpsc, oneshot};

use super::TunnelConfig;
use crate::platform::openconnect::VerifyError;
use crate::platform::process::{self, GatedStdin, RunningChild, Spawned};

/// How a start ended.
#[derive(Debug)]
pub(crate) enum StartOutcome {
    /// openconnect runs; the secret and `\n` were written; a password run's stdin is returned
    /// for the OTP answer (a cookie run's was closed).
    Started(RunningChild, mpsc::Receiver<Signal>, Option<GatedStdin>),
    /// `verify()` refused.
    Unavailable(UnavailableReason),
    /// No child was started.
    SpawnFailed,
    /// The child runs but its stdin could not be written.
    StdinFailed(RunningChild, mpsc::Receiver<Signal>),
    /// The kill switch's arm (or disarm) failed or ran past the arm wait; nothing was spawned
    /// (task 032).
    KillSwitchFailed,
}

/// The kill-switch reply a start waits for before `verify()` (task 032).
#[derive(Debug)]
pub(crate) enum KsWait {
    /// An arm: its outcome gives openconnect's `--resolve` address.
    Arm(oneshot::Receiver<Result<ArmOutcome, KillSwitchError>>),
    /// A disarm.
    Disarm(oneshot::Receiver<Result<(), KillSwitchError>>),
}

/// Waits at most `wait` for the kill-switch reply: `Ok(resolve address)` or `Err(())`.
async fn kill_switch(ks: KsWait, wait: std::time::Duration) -> Result<Option<IpAddr>, ()> {
    match ks {
        KsWait::Arm(rx) => match tokio::time::timeout(wait, rx).await {
            Ok(Ok(Ok(outcome))) => Ok(outcome.resolve),
            _ => Err(()),
        },
        KsWait::Disarm(rx) => match tokio::time::timeout(wait, rx).await {
            Ok(Ok(Ok(()))) => Ok(None),
            _ => Err(()),
        },
    }
}

/// The kind of a `verify()` refusal (exhaustive: no default arm).
pub(crate) const fn reason_of(e: VerifyError) -> UnavailableReason {
    match e {
        VerifyError::Pin { .. } => UnavailableReason::Pin,
        VerifyError::VersionSpawn(_) => UnavailableReason::VersionSpawn,
        VerifyError::VersionTimeout => UnavailableReason::VersionTimeout,
        VerifyError::VersionExit => UnavailableReason::VersionExit,
        VerifyError::VersionUnsupported => UnavailableReason::VersionUnsupported,
    }
}

/// Waits for the kill-switch reply first (task 032: a failure or the arm wait passing →
/// [`StartOutcome::KillSwitchFailed`], nothing spawned), then runs `verify()` on a blocking
/// thread, then spawns openconnect with 005's argv and writes the
/// secret to its stdin: a `Password` runs with `--passwd-on-stdin --printcookie` and its output in
/// [`OutputMode::PrintCookie`] and keeps its stdin open for one answer (task 018), a `Cookie` with
/// `--cookie-on-stdin` in [`OutputMode::Plain`], its stdin closed after the cookie. `secret` is
/// dropped (zeroized) when this returns, on every branch.
pub(crate) async fn start(
    cfg: Arc<TunnelConfig>,
    profile: Profile,
    secret: Secret,
    ks: KsWait,
) -> StartOutcome {
    let Ok(resolve) = kill_switch(ks, cfg.arm_wait).await else {
        return StartOutcome::KillSwitchFailed;
    };
    let auth = secret.auth();
    let verify = Arc::clone(&cfg.verify);
    let verified = match tokio::task::spawn_blocking(move || verify()).await {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return StartOutcome::Unavailable(reason_of(e)),
        Err(_) => return StartOutcome::SpawnFailed,
    };
    let argv = args::build_with_resolve(profile.fields(), auth, resolve);
    let env = ProfileEnv::of(profile.fields());
    let Ok(Spawned {
        child,
        mut stdin,
        signals,
    }) = process::spawn(&verified, argv, &env, OutputMode::of(auth))
    else {
        return StartOutcome::SpawnFailed;
    };
    #[cfg(test)]
    if let Some(hook) = cfg.before_stdin.clone() {
        let pid = child.id().unwrap_or(0);
        let _ = tokio::task::spawn_blocking(move || hook(pid)).await;
    }
    match process::write_secret(&mut stdin, &secret).await {
        Ok(()) => {
            // Only a password run answers a code; any other run's stdin closes here.
            let kept = (auth == AuthInput::Password).then_some(stdin);
            StartOutcome::Started(child, signals, kept)
        }
        Err(_) => StartOutcome::StdinFailed(child, signals),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocui_core::openconnect::{PinReason, PinnedFile};

    /// T13: each `VerifyError` maps to its kind; the encoded reply holds no path.
    #[test]
    fn reason_of_each_verify_error() {
        let mut cases = vec![
            (
                VerifyError::VersionSpawn(std::io::ErrorKind::NotFound),
                UnavailableReason::VersionSpawn,
            ),
            (
                VerifyError::VersionTimeout,
                UnavailableReason::VersionTimeout,
            ),
            (VerifyError::VersionExit, UnavailableReason::VersionExit),
            (
                VerifyError::VersionUnsupported,
                UnavailableReason::VersionUnsupported,
            ),
        ];
        for file in [PinnedFile::Openconnect, PinnedFile::VpncScript] {
            for reason in [
                PinReason::Missing,
                PinReason::Stat,
                PinReason::Symlink,
                PinReason::NotRegular,
                PinReason::NotRootOwned,
                PinReason::Writable,
                PinReason::ParentNotDirectory,
                PinReason::ParentNotRootOwned,
                PinReason::ParentWritable,
                PinReason::Acl,
                PinReason::ParentAcl,
            ] {
                cases.push((VerifyError::Pin { file, reason }, UnavailableReason::Pin));
            }
        }
        for (e, want) in cases {
            assert_eq!(reason_of(e), want, "{e:?}");
            let frame = ocui_core::ipc::encode(&ocui_core::ipc::Reply::Refused {
                error: ocui_core::ipc::TunnelError::OpenconnectUnavailable {
                    reason: reason_of(e),
                },
            })
            .unwrap();
            assert!(!String::from_utf8_lossy(&frame).contains('/'));
        }
    }
}
