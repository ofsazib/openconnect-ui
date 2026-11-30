//! The pfctl commands (Guard 4, by construction): [`PfCommand`] is the closed list of the four
//! argv shapes the Helper runs `/sbin/pfctl` with; the rules go only on stdin ([`PfCommand::Load`]).
//! [`Token`] is pf's enable reference (`pfctl -E` prints it, `pfctl -X` releases it).

use std::fmt;

use super::{ANCHOR, MAX_STATE_BYTES};

/// pf's enable reference (`uint64_t`): taken by `pfctl -E`, released by `pfctl -X <token>`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Token(u64);

impl Token {
    /// The value.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Parses 1 to 20 ASCII digits that fit `u64` (the state file's `token`).
    ///
    /// # Errors
    /// [`BadToken`] for any other text.
    pub fn parse_decimal(text: &str) -> Result<Self, BadToken> {
        if text.is_empty() || text.len() > 20 || !text.bytes().all(|b| b.is_ascii_digit()) {
            return Err(BadToken);
        }
        text.parse::<u64>().map(Self).map_err(|_| BadToken)
    }

    /// The token in `pfctl -E`'s output: exactly one line in stdout and stderr together that
    /// contains `Token`, and that line is exactly `Token : <1-20 digits fitting u64>`. Each
    /// stream is read only up to [`MAX_STATE_BYTES`].
    ///
    /// # Errors
    /// [`BadToken`] for any other output.
    pub fn from_enable_output(out: &PfOutput) -> Result<Self, BadToken> {
        if out.stdout.len() > MAX_STATE_BYTES || out.stderr.len() > MAX_STATE_BYTES {
            return Err(BadToken);
        }
        let mut found: Option<Token> = None;
        for stream in [&out.stdout, &out.stderr] {
            let text = std::str::from_utf8(stream).map_err(|_| BadToken)?;
            for line in text.lines().filter(|l| l.contains("Token")) {
                let digits = line.strip_prefix("Token : ").ok_or(BadToken)?;
                let token = Self::parse_decimal(digits)?;
                if found.replace(token).is_some() {
                    return Err(BadToken);
                }
            }
        }
        found.ok_or(BadToken)
    }

    /// A token for tests.
    #[cfg(test)]
    pub(crate) const fn for_tests(v: u64) -> Self {
        Self(v)
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

/// pfctl's output was not exactly one token, or a stored token is not 1–20 digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("no valid pf token")]
pub struct BadToken;

/// The pfctl commands (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PfCommand {
    /// `-E`: enable pf, taking a reference token.
    Enable,
    /// `-X <token>`: release a reference token.
    Release(Token),
    /// `-a <anchor> -f -`: load the anchor's rules from stdin.
    Load,
    /// `-a <anchor> -F rules`: flush the anchor's rules.
    Flush,
}

impl PfCommand {
    /// The argv after the program (one of the four fixed shapes).
    #[must_use]
    pub fn argv(&self) -> Vec<String> {
        match self {
            Self::Enable => vec!["-E".into()],
            Self::Release(t) => vec!["-X".into(), t.get().to_string()],
            Self::Load => vec!["-a".into(), ANCHOR.into(), "-f".into(), "-".into()],
            Self::Flush => vec!["-a".into(), ANCHOR.into(), "-F".into(), "rules".into()],
        }
    }

    /// Whether the rules go on stdin (only [`PfCommand::Load`]).
    #[must_use]
    pub const fn stdin(&self) -> bool {
        matches!(self, Self::Load)
    }
}

/// What a pfctl run printed (each stream capped at [`MAX_STATE_BYTES`] by the runner).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PfOutput {
    /// Standard output.
    pub stdout: Vec<u8>,
    /// Standard error.
    pub stderr: Vec<u8>,
}

/// Why a pfctl run failed (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PfError {
    /// The program could not be started.
    #[error("pfctl could not be started")]
    Spawn(std::io::ErrorKind),
    /// It exited with a non-zero status (`None`: ended by a signal).
    #[error("pfctl failed")]
    Exit(Option<i32>),
    /// It ran past the deadline and was killed.
    #[error("pfctl timed out")]
    TimedOut,
    /// `-E` printed no valid token.
    #[error("pfctl printed no token")]
    BadToken,
}

#[cfg(test)]
mod tests {
    use super::{BadToken, PfCommand, PfOutput, Token};

    /// T6: the four argv shapes exactly.
    #[test]
    fn argv_closed_list() {
        let a = "com.apple/250.dev.ofsazib.openconnect-ui";
        assert_eq!(PfCommand::Enable.argv(), ["-E"]);
        assert_eq!(PfCommand::Load.argv(), ["-a", a, "-f", "-"]);
        assert_eq!(PfCommand::Flush.argv(), ["-a", a, "-F", "rules"]);
        assert_eq!(
            PfCommand::Release(Token::for_tests(u64::MAX)).argv(),
            ["-X", "18446744073709551615"]
        );
        assert_eq!(PfCommand::Release(Token::for_tests(0)).argv(), ["-X", "0"]);
        for (c, stdin) in [
            (PfCommand::Enable, false),
            (PfCommand::Release(Token::for_tests(1)), false),
            (PfCommand::Load, true),
            (PfCommand::Flush, false),
        ] {
            assert_eq!(c.stdin(), stdin, "{c:?}");
        }
    }

    fn out(stdout: &str, stderr: &str) -> PfOutput {
        PfOutput {
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    /// T7: `-E`'s output → a token, or `BadToken`.
    #[test]
    fn token_from_enable_output() {
        let ok = |o: &PfOutput| Token::from_enable_output(o).map(Token::get);
        assert_eq!(
            ok(&out("", "pf enabled\nToken : 9493402426423495167\n")),
            Ok(9_493_402_426_423_495_167)
        );
        assert_eq!(ok(&out("Token : 18446744073709551615\n", "")), Ok(u64::MAX));
        assert_eq!(ok(&out("Token : 0", "")), Ok(0));
        for bad in [
            out("Token : 18446744073709551616\n", ""),
            out("Token: 1\n", ""),
            out("Token : -1\n", ""),
            out("Token : 1x\n", ""),
            out("Token : \n", ""),
            out("Token : 1\nToken : 2\n", ""),
            out("Token : 1\n", "Token : 1\n"),
            out("pf enabled\n", ""),
            out("", ""),
            out("Token : 123456789012345678901\n", ""),
            out(" Token : 1\n", ""),
            PfOutput {
                stdout: vec![b'1'; 4097],
                stderr: b"Token : 1\n".to_vec(),
            },
            PfOutput {
                stdout: vec![0xff, b'\n'],
                stderr: b"Token : 1\n".to_vec(),
            },
        ] {
            assert_eq!(Token::from_enable_output(&bad), Err(BadToken), "{bad:?}");
        }
    }

    #[test]
    fn token_parse_decimal_bounds() {
        assert_eq!(Token::parse_decimal("1").map(Token::get), Ok(1));
        assert_eq!(
            Token::parse_decimal("18446744073709551615").map(Token::get),
            Ok(u64::MAX)
        );
        for bad in [
            "",
            "18446744073709551616",
            "1a",
            "-1",
            "+1",
            " 1",
            "123456789012345678901",
            "1;2",
        ] {
            assert_eq!(Token::parse_decimal(bad), Err(BadToken), "{bad}");
        }
    }

    #[test]
    fn token_debug_is_redacted() {
        assert_eq!(format!("{:?}", Token::for_tests(77)), "Token(<redacted>)");
    }
}
