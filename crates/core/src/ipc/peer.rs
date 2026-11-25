//! The Helper's peer check.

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_policy_allows_only_the_allowed_uid() {
        let policy = PeerPolicy { allowed_uid: 501 };
        assert_eq!(policy.check(501), Ok(()));
        for uid in [0, 500, 502, u32::MAX] {
            assert_eq!(policy.check(uid), Err(IpcError::PeerRejected), "uid {uid}");
        }
    }
}
