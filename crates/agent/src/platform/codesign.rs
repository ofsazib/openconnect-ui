//! The control socket's peer checks on macOS (task 036): the peer's audit token from the socket
//! (`getsockopt(LOCAL_PEERTOKEN)`) and, in a team-id build, its code signature: `SecCode` from
//! that token (`SecCodeCopyGuestWithAttributes` with the audit attribute only) checked with
//! `SecCodeCheckValidity` against [`ocui_core::ipc::requirement`] (the Agent or the `ocui` CLI
//! of that team: `identifier "<bundle id>"` or `identifier "<bundle id>.cli"`; the Agent's own
//! identifier since task 037, for a second launch's `Activate`).

use std::io;
use std::os::fd::AsFd;
use std::sync::Arc;

use core_foundation::base::TCFType;
use core_foundation::data::CFData;
use nix::sys::socket::getsockopt;
use nix::sys::socket::sockopt::LocalPeerToken;
use ocui_core::ipc::{
    BUILD_SIGNATURE_POLICY, SignatureFailure, SignaturePolicy, TeamId, classify_check_status,
    requirement,
};
use security_framework::os::macos::code_signing::{
    Flags, GuestAttributes, SecCode, SecRequirement,
};

use crate::runtime::control::{ControlSignature, ControlVerifier, Token};

/// The audit token of the process on the other end of `socket`.
///
/// # Errors
/// When the socket option can't be read.
pub fn peer_audit_token(socket: &impl AsFd) -> io::Result<Token> {
    getsockopt(socket, LocalPeerToken)
        .map(|token| token.val)
        .map_err(io::Error::from)
}

fn parse(text: &str) -> Result<SecRequirement, SignatureFailure> {
    text.parse::<SecRequirement>()
        .map_err(|e| SignatureFailure::Invalid { status: e.code() })
}

/// The real verifier: the Agent-or-`ocui` requirement of one team.
struct SecCliVerifier {
    requirement: String,
}

impl ControlVerifier for SecCliVerifier {
    // `SecRequirement` and `SecCode` are not `Send`/`Sync`: the requirement is parsed again here,
    // on the blocking thread that uses it.
    fn verify(&self, token: &Token) -> Result<(), SignatureFailure> {
        let requirement = parse(&self.requirement)?;
        let bytes: Vec<u8> = token.iter().flat_map(|w| w.to_ne_bytes()).collect();
        let data = CFData::from_buffer(&bytes);
        let mut attrs = GuestAttributes::new();
        attrs.set_audit_token(data.as_concrete_TypeRef());
        let code = SecCode::copy_guest_with_attribues(None, &attrs, Flags::NONE)
            .map_err(|e| SignatureFailure::NoGuest { status: e.code() })?;
        code.check_validity(Flags::NONE, &requirement)
            .map_err(|e| classify_check_status(e.code()))
    }
}

/// The check of a build with `policy`: `DevBuild` → [`ControlSignature::Disabled`];
/// `Enforced(team)` → a verifier of that team's Agent-or-`ocui` requirement, or `None` when the
/// requirement does not parse (the control socket is then not served).
#[must_use]
pub fn control_signature_of(policy: SignaturePolicy) -> Option<ControlSignature> {
    match policy {
        SignaturePolicy::DevBuild => Some(ControlSignature::Disabled),
        SignaturePolicy::Enforced(team) => verifier(team)
            .map(|v| ControlSignature::Enforced(Arc::new(v)))
            .ok(),
    }
}

fn verifier(team: TeamId) -> Result<SecCliVerifier, SignatureFailure> {
    let text = requirement(team);
    parse(&text)?;
    Ok(SecCliVerifier { requirement: text })
}

/// This build's check ([`BUILD_SIGNATURE_POLICY`]).
#[must_use]
pub fn control_signature() -> Option<ControlSignature> {
    control_signature_of(BUILD_SIGNATURE_POLICY)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::panic,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use super::*;

    /// The requirement of a test team parses; a dev build has no verifier.
    #[test]
    fn signature_of_each_policy() {
        let team = TeamId::parse("TESTTEAM01").unwrap();
        assert!(matches!(
            control_signature_of(SignaturePolicy::Enforced(team)),
            Some(ControlSignature::Enforced(_))
        ));
        assert!(matches!(
            control_signature_of(SignaturePolicy::DevBuild),
            Some(ControlSignature::Disabled)
        ));
    }

    /// Task 037 G3 (D1): the verifier checks `requirement(team)`: the team anchor and the
    /// Agent's or the CLI's identifier, nothing else.
    #[test]
    fn control_verifier_uses_the_app_or_cli_requirement() {
        let team = TeamId::parse("TESTTEAM01").unwrap();
        let v = verifier(team).unwrap();
        assert_eq!(v.requirement, requirement(team));
        let [app, cli] = ocui_core::ipc::ALLOWED_IDENTIFIERS;
        assert_eq!(
            v.requirement,
            format!(
                "anchor apple generic and certificate leaf[subject.OU] = \"TESTTEAM01\" and (identifier \"{app}\" or identifier \"{cli}\")"
            )
        );
        assert!(parse(&v.requirement).is_ok());
    }

    /// This process is not signed by the test team: its own token is refused.
    #[test]
    fn own_token_fails_the_test_team_requirement() {
        let (a, _b) = std::os::unix::net::UnixStream::pair().unwrap();
        let token = peer_audit_token(&a).unwrap();
        assert_eq!(token[5], std::process::id());
        let v = verifier(TeamId::parse("TESTTEAM01").unwrap()).unwrap();
        assert!(v.verify(&token).is_err());
    }
}
