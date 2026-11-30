//! The Helper's code-signature peer check (task 030): the peer's audit token, verified on the
//! blocking pool within `timeout`, at most [`SIGNATURE_CHECK_PERMITS`] (4) checks at once; only a
//! verifier `Ok` passes, every other outcome (each [`SignatureFailure`], a timeout, a panic)
//! refuses.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use ocui_core::ipc::{SIGNATURE_CHECK_PERMITS, SignatureFailure};
use tokio::sync::Semaphore;

/// A peer's audit token (`audit_token_t`, 8 words) as `getsockopt(LOCAL_PEERTOKEN)` returns it.
/// It is made only from that socket option (`platform::codesign::peer_audit_token`) or, in
/// tests, from raw words; it has no constructor from a pid.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AuditToken([u32; 8]);

impl AuditToken {
    /// Wraps the words `LOCAL_PEERTOKEN` returned.
    pub(crate) const fn from_raw(words: [u32; 8]) -> Self {
        Self(words)
    }

    /// The token's words, in order.
    #[must_use]
    pub const fn words(&self) -> [u32; 8] {
        self.0
    }
}

impl fmt::Debug for AuditToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AuditToken(..)")
    }
}

/// Checks the code signature of the process an audit token names. Blocking: it runs on tokio's
/// blocking pool.
pub trait PeerVerifier: Send + Sync + 'static {
    /// `Ok` when the token's code satisfies the build's requirement.
    ///
    /// # Errors
    /// The failure kind otherwise.
    fn verify(&self, token: &AuditToken) -> Result<(), SignatureFailure>;
}

/// The signature check a connection runs after the uid check.
#[derive(Clone)]
pub enum SignatureCheck {
    /// A dev build (empty team id): no signature check.
    Disabled,
    /// A team-id build: every peer is verified.
    Enforced {
        /// The verifier.
        verifier: Arc<dyn PeerVerifier>,
        /// The deadline of one check, the wait for a permit included.
        timeout: Duration,
        /// [`SIGNATURE_CHECK_PERMITS`] permits shared by all connections.
        permits: Arc<Semaphore>,
    },
}

impl SignatureCheck {
    /// An enforced check with its own [`SIGNATURE_CHECK_PERMITS`] permits.
    #[must_use]
    pub fn enforced(verifier: Arc<dyn PeerVerifier>, timeout: Duration) -> Self {
        Self::Enforced {
            verifier,
            timeout,
            permits: Arc::new(Semaphore::new(SIGNATURE_CHECK_PERMITS)),
        }
    }
}

impl fmt::Debug for SignatureCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disabled => f.write_str("Disabled"),
            Self::Enforced { timeout, .. } => f
                .debug_struct("Enforced")
                .field("timeout", timeout)
                .finish_non_exhaustive(),
        }
    }
}

/// Runs `check` for one peer. `Disabled` → `Ok` without reading the token. `Enforced` → the
/// token (an error → `TokenUnavailable`), then a permit and the verifier on a blocking thread,
/// both within `timeout` (past it → `Timeout`); the permit is held until the verifier returns,
/// even after the timeout. Only the verifier's `Ok` passes; its panic → `VerifierFailed`.
///
/// # Errors
/// The [`SignatureFailure`] that refuses the peer.
pub async fn check_signature(
    check: &SignatureCheck,
    token: impl FnOnce() -> io::Result<AuditToken>,
) -> Result<(), SignatureFailure> {
    let SignatureCheck::Enforced {
        verifier,
        timeout,
        permits,
    } = check
    else {
        return Ok(());
    };
    let Ok(token) = token() else {
        return Err(SignatureFailure::TokenUnavailable);
    };
    let verifier = Arc::clone(verifier);
    let permits = Arc::clone(permits);
    let run = async move {
        let Ok(permit) = permits.acquire_owned().await else {
            return Err(SignatureFailure::VerifierFailed);
        };
        match tokio::task::spawn_blocking(move || {
            let _permit = permit;
            verifier.verify(&token)
        })
        .await
        {
            Ok(result) => result,
            Err(_) => Err(SignatureFailure::VerifierFailed),
        }
    };
    match tokio::time::timeout(*timeout, run).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(failure)) => Err(failure),
        Err(_) => Err(SignatureFailure::Timeout),
    }
}
