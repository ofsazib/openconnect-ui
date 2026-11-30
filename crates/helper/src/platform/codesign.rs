//! The peer's code signature (task 030): its audit token from the socket
//! (`getsockopt(LOCAL_PEERTOKEN)`), its `SecCode` from that token
//! (`SecCodeCopyGuestWithAttributes` with the audit attribute only), and `SecCodeCheckValidity`
//! against the build's requirement ([`ocui_core::ipc::requirement`]).

use std::io;
use std::os::fd::AsFd;
use std::sync::Arc;

use core_foundation::base::TCFType;
use core_foundation::data::CFData;
use nix::sys::socket::getsockopt;
use nix::sys::socket::sockopt::LocalPeerToken;
use ocui_core::ipc::{SignatureFailure, TeamId, classify_check_status, requirement};
use security_framework::os::macos::code_signing::{
    Flags, GuestAttributes, SecCode, SecRequirement,
};

use crate::server::signature::{AuditToken, PeerVerifier};

/// The audit token of the process on the other end of `socket`.
///
/// # Errors
/// When the socket option can't be read.
pub fn peer_audit_token(socket: &impl AsFd) -> io::Result<AuditToken> {
    getsockopt(socket, LocalPeerToken)
        .map(|token| AuditToken::from_raw(token.val))
        .map_err(io::Error::from)
}

/// The real verifier: the requirement text of one team id.
#[derive(Debug)]
pub struct SecVerifier {
    requirement: String,
}

impl SecVerifier {
    /// A verifier for `team`; the requirement text is parsed once here so a text the Security
    /// framework refuses stops the Helper's start.
    ///
    /// # Errors
    /// `Invalid { status }` when the requirement does not parse.
    pub fn new(team: TeamId) -> Result<Self, SignatureFailure> {
        let text = requirement(team);
        parse(&text)?;
        Ok(Self { requirement: text })
    }
}

fn parse(text: &str) -> Result<SecRequirement, SignatureFailure> {
    text.parse::<SecRequirement>()
        .map_err(|e| SignatureFailure::Invalid { status: e.code() })
}

impl PeerVerifier for SecVerifier {
    // `SecRequirement` and `SecCode` are not `Send`/`Sync`: the requirement is parsed again here,
    // on the blocking thread that uses it.
    fn verify(&self, token: &AuditToken) -> Result<(), SignatureFailure> {
        let requirement = parse(&self.requirement)?;
        let bytes: Vec<u8> = token.words().iter().flat_map(|w| w.to_ne_bytes()).collect();
        let data = CFData::from_buffer(&bytes);
        let mut attrs = GuestAttributes::new();
        attrs.set_audit_token(data.as_concrete_TypeRef());
        let code = SecCode::copy_guest_with_attribues(None, &attrs, Flags::NONE)
            .map_err(|e| SignatureFailure::NoGuest { status: e.code() })?;
        code.check_validity(Flags::NONE, &requirement)
            .map_err(|e| classify_check_status(e.code()))
    }
}

/// The production verifier factory: a [`SecVerifier`] for `team`.
///
/// # Errors
/// When the requirement does not parse (its status in the message).
pub fn shared_verifier(team: TeamId) -> anyhow::Result<Arc<dyn PeerVerifier>> {
    SecVerifier::new(team)
        .map(|v| Arc::new(v) as Arc<dyn PeerVerifier>)
        .map_err(|f| anyhow::anyhow!("status {}", f.status().unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use super::*;

    /// T22: the requirement text of a test team compiles with `SecRequirementCreateWithString`.
    #[test]
    fn requirement_parses() {
        let team = TeamId::parse("TESTTEAM01").unwrap();
        assert!(SecVerifier::new(team).is_ok());
        assert!(shared_verifier(team).is_ok());
    }

    #[test]
    fn audit_token_of_a_socket_pair_names_this_process() {
        let (a, _b) = std::os::unix::net::UnixStream::pair().unwrap();
        let token = peer_audit_token(&a).unwrap();
        assert_eq!(token.words()[5], std::process::id());
        assert_eq!(token.words()[1], nix::unistd::geteuid().as_raw());
    }
}
