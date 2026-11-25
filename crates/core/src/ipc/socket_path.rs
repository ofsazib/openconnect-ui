//! The Helper socket's path, checked before any `bind` or `connect`.

use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::BUNDLE_ID;

/// The longest socket path accepted, in bytes: macOS `sun_path` holds 104 bytes including the
/// terminating NUL.
pub const MAX_SOCKET_PATH_BYTES: usize = 103;

/// Why a socket path was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SocketPathError {
    /// Not an absolute path.
    #[error("the socket path must be absolute")]
    Relative,
    /// Longer than [`MAX_SOCKET_PATH_BYTES`].
    #[error("the socket path is longer than {MAX_SOCKET_PATH_BYTES} bytes")]
    TooLong,
    /// Holds a NUL byte.
    #[error("the socket path holds a NUL byte")]
    Nul,
}

/// An absolute, NUL-free path of at most [`MAX_SOCKET_PATH_BYTES`] bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketPath(PathBuf);

impl SocketPath {
    /// The production path, `/var/run/<bundle id>/helper.sock`.
    #[must_use]
    pub fn production() -> Self {
        SocketPath(PathBuf::from(format!("/var/run/{BUNDLE_ID}/helper.sock")))
    }

    /// The path.
    #[must_use]
    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

impl TryFrom<&OsStr> for SocketPath {
    type Error = SocketPathError;

    fn try_from(raw: &OsStr) -> Result<Self, Self::Error> {
        let bytes = raw.as_encoded_bytes();
        if bytes.contains(&0) {
            return Err(SocketPathError::Nul);
        }
        if bytes.len() > MAX_SOCKET_PATH_BYTES {
            return Err(SocketPathError::TooLong);
        }
        let path = Path::new(raw);
        if !path.is_absolute() {
            return Err(SocketPathError::Relative);
        }
        Ok(SocketPath(path.to_path_buf()))
    }
}

impl FromStr for SocketPath {
    type Err = SocketPathError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        SocketPath::try_from(OsStr::new(s))
    }
}

impl fmt::Display for SocketPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<SocketPath, SocketPathError> {
        SocketPath::try_from(OsStr::new(s))
    }

    #[test]
    fn socket_path_rules() {
        let at_max = format!("/{}", "a".repeat(MAX_SOCKET_PATH_BYTES - 1));
        let over_max = format!("/{}", "a".repeat(MAX_SOCKET_PATH_BYTES));
        assert_eq!(
            parse("/tmp/a.sock").map(|p| p.to_string()),
            Ok("/tmp/a.sock".to_owned())
        );
        assert_eq!(
            parse(&at_max).map(|p| p.as_path().as_os_str().len()),
            Ok(103)
        );
        let cases = [
            ("a.sock", SocketPathError::Relative),
            ("./a", SocketPathError::Relative),
            ("", SocketPathError::Relative),
            (over_max.as_str(), SocketPathError::TooLong),
            ("/tmp/a\0b", SocketPathError::Nul),
        ];
        for (input, want) in cases {
            assert_eq!(parse(input), Err(want), "{input:?}");
        }
    }

    #[test]
    fn production_path_derives_from_the_bundle_id() {
        let path = SocketPath::production();
        assert_eq!(
            path.to_string(),
            "/var/run/dev.ofsazib.openconnect-ui/helper.sock"
        );
        assert_eq!(SocketPath::try_from(path.as_path().as_os_str()), Ok(path));
    }
}
