//! The `openconnect --version` rule: the first line must be `OpenConnect version v9.` followed by
//! 1–4 ASCII digits, then the end of the line or a byte that is not a digit.
//!
//! The first line comes from the first [`MAX_VERSION_OUTPUT`] bytes only: the bytes before the
//! first `\n` when one is among them; else the whole output when it is at most
//! [`MAX_VERSION_OUTPUT`] bytes long; else there is no first line and the output is refused.
//! `packaging/helper-install.sh` applies the same rule to the copy it installs.

use std::time::Duration;

/// How long `openconnect --version` may run before it is killed and refused.
pub const VERSION_DEADLINE: Duration = Duration::from_secs(5);

/// How many bytes of `--version` output are kept; the rest is read and dropped.
pub const MAX_VERSION_OUTPUT: usize = 4096;

const PREFIX: &[u8] = b"OpenConnect version v9.";
const MAX_MINOR_DIGITS: usize = 4;

/// An accepted openconnect version: 9.`minor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenconnectVersion {
    minor: u16,
}

impl OpenconnectVersion {
    /// The minor version (the `N` of `v9.N`).
    #[must_use]
    pub const fn minor(self) -> u16 {
        self.minor
    }
}

/// Why `--version` output was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VersionError {
    /// The first line is not `OpenConnect version v9.N`, or there is no first line within
    /// [`MAX_VERSION_OUTPUT`] bytes.
    #[error("openconnect --version is not OpenConnect version v9.N")]
    Unsupported,
}

/// Parses `--version` output: `head` is its first bytes (at most [`MAX_VERSION_OUTPUT`]; more are
/// ignored) and `more` says whether the output went on past them.
///
/// # Errors
///
/// [`VersionError::Unsupported`] for every output outside the rule in the module docs.
pub fn parse_version_output(head: &[u8], more: bool) -> Result<OpenconnectVersion, VersionError> {
    let more = more || head.len() > MAX_VERSION_OUTPUT;
    let head = &head[..head.len().min(MAX_VERSION_OUTPUT)];
    let line = match head.iter().position(|&b| b == b'\n') {
        Some(i) => &head[..i],
        None if !more => head,
        None => return Err(VersionError::Unsupported),
    };
    let rest = line.strip_prefix(PREFIX).ok_or(VersionError::Unsupported)?;
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || digits > MAX_MINOR_DIGITS {
        return Err(VersionError::Unsupported);
    }
    let minor = rest[..digits]
        .iter()
        .fold(0u16, |n, &d| n * 10 + u16::from(d - b'0'));
    Ok(OpenconnectVersion { minor })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocui_test_support::OPENCONNECT_VERSION_SHAPES;

    #[test]
    fn shapes() {
        for &(out, want) in OPENCONNECT_VERSION_SHAPES {
            let got = parse_version_output(out, false)
                .ok()
                .map(OpenconnectVersion::minor);
            assert_eq!(got, want, "{:?}", String::from_utf8_lossy(out));
        }
    }

    fn line_of(len: usize) -> Vec<u8> {
        let mut v = b"OpenConnect version v9.21 ".to_vec();
        v.resize(len, b'x');
        v
    }

    #[test]
    fn first_line_boundaries() {
        let ok = Ok(OpenconnectVersion { minor: 21 });
        let mut l4095 = line_of(4095);
        l4095.push(b'\n');
        assert_eq!(parse_version_output(&l4095, false), ok);
        assert_eq!(parse_version_output(&l4095, true), ok);
        let l4096 = line_of(4096);
        assert_eq!(parse_version_output(&l4096, false), ok);
        assert_eq!(
            parse_version_output(&l4096, true),
            Err(VersionError::Unsupported)
        );
        // A head longer than the cap is cut to the cap: the `\n` at byte 4097 is not seen.
        let mut l4096n = line_of(4096);
        l4096n.push(b'\n');
        assert_eq!(
            parse_version_output(&l4096n, false),
            Err(VersionError::Unsupported)
        );
        assert_eq!(
            parse_version_output(&line_of(8192), false),
            Err(VersionError::Unsupported)
        );
        // v9 line then a long tail: the line ends within the first 4096 bytes.
        let mut tail = b"OpenConnect version v9.21\n".to_vec();
        tail.resize(MAX_VERSION_OUTPUT, b'x');
        assert_eq!(parse_version_output(&tail, true), ok);
    }

    #[test]
    fn deadline_and_cap() {
        assert_eq!(VERSION_DEADLINE, Duration::from_secs(5));
        assert_eq!(MAX_VERSION_OUTPUT, 4096);
    }
}
