//! Peer checks: the Helper's uid policy and code-signature policy (team id, requirement text, the
//! XPC Mach service name), and the signature-check bounds, requirement and failure kinds the
//! Agent's control socket uses (task 036).

use std::time::Duration;

use super::IpcError;

/// Allows exactly one UID to talk to the Helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerPolicy {
    /// The only UID allowed.
    pub allowed_uid: u32,
}

impl PeerPolicy {
    /// `Ok` when `peer_uid` is the allowed UID.
    ///
    /// # Errors
    /// [`IpcError::PeerRejected`] for every other UID.
    pub fn check(self, peer_uid: u32) -> Result<(), IpcError> {
        if peer_uid == self.allowed_uid {
            Ok(())
        } else {
            Err(IpcError::PeerRejected)
        }
    }
}

/// The deadline of one peer signature check (task 030); a check still running then refuses the
/// peer.
pub const SIGNATURE_CHECK_TIMEOUT: Duration = Duration::from_secs(2);

/// How many peer signature checks run at once; a peer still waiting for one at
/// [`SIGNATURE_CHECK_TIMEOUT`] is refused.
pub const SIGNATURE_CHECK_PERMITS: usize = 4;

/// The signing identifiers a peer may carry (closed list): the Agent app and the `ocui` CLI.
pub const ALLOWED_IDENTIFIERS: [&str; 2] = [
    env!("OCUI_BUNDLE_ID"),
    concat!(env!("OCUI_BUNDLE_ID"), ".cli"),
];

/// The Helper's XPC Mach service name, `<bundle id>.helper` (task 030.01): the Helper's
/// `LaunchDaemon` plist registers it under `MachServices`, and the Agent looks it up.
pub const MACH_SERVICE_NAME: &str = concat!(env!("OCUI_BUNDLE_ID"), ".helper");

/// The longest [`MachServiceName`], in bytes.
pub const MAX_MACH_SERVICE_NAME: usize = 128;

/// An XPC Mach service name: 1..=[`MAX_MACH_SERVICE_NAME`] bytes, each `A-Z`, `a-z`, `0-9`, `.`
/// or `-` (so it holds no NUL and no path separator). The production name is
/// [`MACH_SERVICE_NAME`]; the debug-only `--test-mach-service` flags of both binaries parse
/// another one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MachServiceName(String);

/// Why a Mach service name was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a Mach service name is 1 to 128 characters of A-Z, a-z, 0-9, '.' and '-'")]
pub struct MachServiceNameError;

impl MachServiceName {
    /// [`MACH_SERVICE_NAME`].
    #[must_use]
    pub fn production() -> Self {
        Self(MACH_SERVICE_NAME.to_owned())
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::str::FromStr for MachServiceName {
    type Err = MachServiceNameError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let ok = (1..=MAX_MACH_SERVICE_NAME).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
        if ok {
            Ok(Self(s.to_owned()))
        } else {
            Err(MachServiceNameError)
        }
    }
}

impl std::fmt::Display for MachServiceName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A Developer ID team id: exactly 10 characters of `A-Z0-9`, so no character of it can change
/// the meaning of the requirement text it is put into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TeamId(&'static str);

/// Why a team id was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a team id is exactly 10 characters of A-Z and 0-9")]
pub struct TeamIdError;

impl TeamId {
    /// Parses a team id: exactly 10 bytes, each `A-Z` or `0-9`.
    ///
    /// # Errors
    /// [`TeamIdError`] for every other string (empty included).
    pub const fn parse(s: &'static str) -> Result<Self, TeamIdError> {
        let bytes = s.as_bytes();
        if bytes.len() != 10 {
            return Err(TeamIdError);
        }
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if !(b.is_ascii_uppercase() || b.is_ascii_digit()) {
                return Err(TeamIdError);
            }
            i += 1;
        }
        Ok(Self(s))
    }

    /// The team id text.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

/// Whether the Helper checks its peers' code signatures. Fixed at build time
/// ([`BUILD_SIGNATURE_POLICY`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignaturePolicy {
    /// Built with an empty team id: the uid check only.
    DevBuild,
    /// Built with a team id: every peer must pass the requirement of [`requirement`].
    Enforced(TeamId),
}

impl SignaturePolicy {
    /// The policy of a build whose team id is `team_id`: empty → [`DevBuild`](Self::DevBuild),
    /// a valid team id → [`Enforced`](Self::Enforced). Evaluated in a `const`, an invalid team id
    /// is a compile error.
    ///
    /// # Panics
    /// On a team id that is neither empty nor valid (`build.rs` already refuses one).
    #[must_use]
    #[expect(
        clippy::panic,
        reason = "const evaluation: an invalid build-time team id must stop the build"
    )]
    pub const fn from_build(team_id: &'static str) -> Self {
        if team_id.is_empty() {
            return Self::DevBuild;
        }
        match TeamId::parse(team_id) {
            Ok(team) => Self::Enforced(team),
            Err(_) => panic!("[workspace.metadata.app] team-id is not 10 characters of A-Z0-9"),
        }
    }
}

/// This build's signature policy, from [`TEAM_ID`](crate::TEAM_ID) at compile time; nothing at
/// run time changes it.
pub const BUILD_SIGNATURE_POLICY: SignaturePolicy = SignaturePolicy::from_build(crate::TEAM_ID);

/// The code requirement a peer must satisfy: an Apple-anchored certificate whose leaf OU is
/// `team`, and one of [`ALLOWED_IDENTIFIERS`]. Built from `team` and the build-time bundle id only.
#[must_use]
pub fn requirement(team: TeamId) -> String {
    let [app, cli] = ALLOWED_IDENTIFIERS;
    format!(
        "anchor apple generic and certificate leaf[subject.OU] = \"{}\" and (identifier \"{app}\" or identifier \"{cli}\")",
        team.as_str()
    )
}

/// The code requirement a peer of the Agent's control socket must satisfy in a team-id build
/// (task 036): an Apple-anchored certificate whose leaf OU is `team`, and the `ocui` CLI's
/// identifier (`<bundle id>.cli`) only.
#[must_use]
pub fn cli_requirement(team: TeamId) -> String {
    let [_, cli] = ALLOWED_IDENTIFIERS;
    format!(
        "anchor apple generic and certificate leaf[subject.OU] = \"{}\" and identifier \"{cli}\"",
        team.as_str()
    )
}

/// Why a peer's signature check refused it (closed list). Each kind is logged by
/// [`kind`](Self::kind); none carries a path or a pid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SignatureFailure {
    /// The peer's audit token could not be read from the socket.
    TokenUnavailable,
    /// No code object for the token (the peer exited, or another lookup error).
    NoGuest {
        /// The Security framework status.
        status: i32,
    },
    /// The peer's code is not signed (`errSecCSUnsigned`).
    Unsigned,
    /// The peer's code does not satisfy the requirement (`errSecCSReqFailed`): ad-hoc, another
    /// team, or an identifier not in [`ALLOWED_IDENTIFIERS`].
    RequirementNotMet,
    /// Any other validity-check status.
    Invalid {
        /// The Security framework status.
        status: i32,
    },
    /// The check did not finish within [`SIGNATURE_CHECK_TIMEOUT`].
    Timeout,
    /// The verifier failed without an answer (it panicked).
    VerifierFailed,
    /// The peer's audit token, re-read before a frame is handled or an event written, differs
    /// from the token the check verified (another process last used the socket, or the peer
    /// exec'd).
    PeerChanged,
}

impl SignatureFailure {
    /// The kind as logged.
    #[must_use]
    pub fn kind(self) -> &'static str {
        match self {
            Self::TokenUnavailable => "token_unavailable",
            Self::NoGuest { .. } => "no_guest",
            Self::Unsigned => "unsigned",
            Self::RequirementNotMet => "requirement_not_met",
            Self::Invalid { .. } => "invalid",
            Self::Timeout => "timeout",
            Self::VerifierFailed => "verifier_failed",
            Self::PeerChanged => "peer_changed",
        }
    }

    /// The Security framework status, for the kinds that carry one.
    #[must_use]
    pub fn status(self) -> Option<i32> {
        match self {
            Self::NoGuest { status } | Self::Invalid { status } => Some(status),
            _ => None,
        }
    }
}

/// `errSecCSUnsigned`.
pub const ERR_SEC_CS_UNSIGNED: i32 = -67062;
/// `errSecCSReqFailed`.
pub const ERR_SEC_CS_REQ_FAILED: i32 = -67050;

/// Maps a failed `SecCodeCheckValidity` status to its kind: [`ERR_SEC_CS_UNSIGNED`] →
/// `Unsigned`, [`ERR_SEC_CS_REQ_FAILED`] → `RequirementNotMet`, every other status → `Invalid`.
#[must_use]
pub fn classify_check_status(status: i32) -> SignatureFailure {
    match status {
        ERR_SEC_CS_UNSIGNED => SignatureFailure::Unsigned,
        ERR_SEC_CS_REQ_FAILED => SignatureFailure::RequirementNotMet,
        status => SignatureFailure::Invalid { status },
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use super::*;

    #[test]
    fn peer_policy_allows_only_the_allowed_uid() {
        let policy = PeerPolicy { allowed_uid: 501 };
        assert_eq!(policy.check(501), Ok(()));
        for uid in [0, 500, 502, u32::MAX] {
            assert_eq!(policy.check(uid), Err(IpcError::PeerRejected), "uid {uid}");
        }
    }

    /// T9: the team id alphabet and length, both sides.
    #[test]
    fn team_id_parse_table() {
        for ok in ["ABCDE12345", "0123456789", "TESTTEAM01", "ZZZZZZZZZZ"] {
            assert_eq!(TeamId::parse(ok).unwrap().as_str(), ok);
        }
        for bad in [
            "",
            "ABCDE1234",
            "ABCDE123456",
            "abcde12345",
            "ABCDE1234\"",
            "ABCDE 1234",
            "ABCDE)1234",
            "ÄBCDE1234",
            "ABCDE-1234",
            "ABCDE\n1234",
        ] {
            assert_eq!(TeamId::parse(bad), Err(TeamIdError), "{bad:?}");
        }
    }

    /// T10: the requirement is built from the team id and the build-time constants only.
    #[test]
    fn requirement_text_is_built_from_constants() {
        let team = TeamId::parse("ABCDE12345").unwrap();
        assert_eq!(
            requirement(team),
            format!(
                "anchor apple generic and certificate leaf[subject.OU] = \"ABCDE12345\" and (identifier \"{0}\" or identifier \"{0}.cli\")",
                crate::BUNDLE_ID
            )
        );
        assert_eq!(
            ALLOWED_IDENTIFIERS,
            [crate::BUNDLE_ID, &format!("{}.cli", crate::BUNDLE_ID)[..]]
        );
        assert_eq!(SignaturePolicy::from_build(""), SignaturePolicy::DevBuild);
        assert_eq!(
            SignaturePolicy::from_build("ABCDE12345"),
            SignaturePolicy::Enforced(team)
        );
        assert_eq!(
            BUILD_SIGNATURE_POLICY,
            SignaturePolicy::from_build(crate::TEAM_ID)
        );
    }

    /// T11: the closed status table; every unknown status is `Invalid` with it.
    #[test]
    fn classify_check_status_table() {
        assert_eq!(classify_check_status(-67062), SignatureFailure::Unsigned);
        assert_eq!(
            classify_check_status(-67050),
            SignatureFailure::RequirementNotMet
        );
        for status in [0, -1, -67030, -67061, i32::MIN, i32::MAX] {
            assert_eq!(
                classify_check_status(status),
                SignatureFailure::Invalid { status }
            );
            assert_eq!(classify_check_status(status).status(), Some(status));
        }
        let kinds = [
            (
                SignatureFailure::TokenUnavailable,
                "token_unavailable",
                None,
            ),
            (
                SignatureFailure::NoGuest { status: -67065 },
                "no_guest",
                Some(-67065),
            ),
            (SignatureFailure::Unsigned, "unsigned", None),
            (
                SignatureFailure::RequirementNotMet,
                "requirement_not_met",
                None,
            ),
            (SignatureFailure::Invalid { status: 7 }, "invalid", Some(7)),
            (SignatureFailure::Timeout, "timeout", None),
            (SignatureFailure::VerifierFailed, "verifier_failed", None),
            (SignatureFailure::PeerChanged, "peer_changed", None),
        ];
        for (failure, kind, status) in kinds {
            assert_eq!(failure.kind(), kind);
            assert_eq!(failure.status(), status);
        }
    }

    /// T41: the Mach service name's alphabet and length, both sides.
    #[test]
    fn mach_service_name_table() {
        assert_eq!(MACH_SERVICE_NAME, format!("{}.helper", crate::BUNDLE_ID));
        assert_eq!(MachServiceName::production().as_str(), MACH_SERVICE_NAME);
        let max = "a".repeat(128);
        for ok in [
            "a.b-c",
            "A",
            "dev.ofsazib.openconnect-ui.test.42.1",
            &max[..],
        ] {
            assert_eq!(ok.parse::<MachServiceName>().unwrap().as_str(), ok);
            assert_eq!(ok.parse::<MachServiceName>().unwrap().to_string(), ok);
        }
        let over = "a".repeat(129);
        for bad in ["", &over[..], "a/b", "a b", "a\0b", "a_b", "é", "a:b"] {
            assert_eq!(
                bad.parse::<MachServiceName>(),
                Err(MachServiceNameError),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn check_bounds_are_two_seconds_and_four_permits() {
        assert_eq!(SIGNATURE_CHECK_TIMEOUT, Duration::from_secs(2));
        assert_eq!(SIGNATURE_CHECK_PERMITS, 4);
    }

    /// Task 036 T-I2: the control socket's requirement names the team and the `.cli` identifier
    /// only.
    #[test]
    fn cli_requirement_text() {
        let team = TeamId::parse("ABCDE12345").unwrap();
        assert_eq!(
            cli_requirement(team),
            format!(
                "anchor apple generic and certificate leaf[subject.OU] = \"ABCDE12345\" and identifier \"{}.cli\"",
                crate::BUNDLE_ID
            )
        );
    }
}
