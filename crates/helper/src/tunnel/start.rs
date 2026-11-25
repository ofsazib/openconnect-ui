//! The start of a `Connect`: verify, build argv, spawn, write the secret (task 006).

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use ocui_core::ipc::{Secret, UnavailableReason};
use ocui_core::openconnect::{AuthInput, args};
use ocui_core::profile::Profile;

use super::TunnelConfig;
use crate::platform::openconnect::VerifyError;
use crate::platform::process::{self, RunningChild};

/// How a start ended.
#[derive(Debug)]
pub(crate) enum StartOutcome {
    /// openconnect runs; the secret and `\n` were written and stdin closed.
    Started(RunningChild, u64),
    /// `verify()` refused.
    Unavailable(UnavailableReason),
    /// No child was started.
    SpawnFailed,
    /// The child runs but its stdin could not be written.
    StdinFailed(RunningChild),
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

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Runs `verify()` on a blocking thread, then spawns openconnect with 005's argv and writes the
/// secret to its stdin. `secret` is dropped (zeroized) when this returns, on every branch.
pub(crate) async fn start(
    cfg: Arc<TunnelConfig>,
    profile: Profile,
    secret: Secret,
) -> StartOutcome {
    let auth = match &secret {
        Secret::Password(_) => AuthInput::Password,
        _ => return StartOutcome::SpawnFailed,
    };
    let verify = Arc::clone(&cfg.verify);
    let verified = match tokio::task::spawn_blocking(move || verify()).await {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return StartOutcome::Unavailable(reason_of(e)),
        Err(_) => return StartOutcome::SpawnFailed,
    };
    let argv = args::build(profile.fields(), auth);
    let Ok((child, stdin)) = process::spawn(&verified, argv) else {
        return StartOutcome::SpawnFailed;
    };
    let since = now_unix_secs();
    #[cfg(test)]
    if let Some(hook) = cfg.before_stdin.clone() {
        let pid = child.id().unwrap_or(0);
        let _ = tokio::task::spawn_blocking(move || hook(pid)).await;
    }
    match process::write_secret(stdin, &secret).await {
        Ok(()) => StartOutcome::Started(child, since),
        Err(_) => StartOutcome::StdinFailed(child),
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
