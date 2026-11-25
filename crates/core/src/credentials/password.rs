//! The VPN password: a [`SecretString`] that passed the password rule.

use std::fmt;

use secrecy::zeroize::Zeroize;
use secrecy::{ExposeSecret, SecretString};

use super::CredentialError;

/// The most bytes a password holds (UTF-8 encoded).
pub const MAX_PASSWORD_BYTES: usize = 1024;

/// Why a password was refused (closed list). It names the rule, never the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum PasswordRule {
    /// Zero bytes.
    #[error("empty")]
    Empty,
    /// More than [`MAX_PASSWORD_BYTES`] bytes.
    #[error("longer than 1024 bytes")]
    TooLong,
    /// Holds a CR (0x0D) or LF (0x0A) byte.
    #[error("contains CR or LF")]
    LineBreak,
    /// Holds a NUL (0x00) byte.
    #[error("contains NUL")]
    Nul,
    /// The bytes are not valid UTF-8.
    #[error("not valid UTF-8")]
    InvalidUtf8,
}

/// A VPN password: valid UTF-8, 1..=1024 bytes, without CR, LF or NUL. Leading and trailing
/// spaces and every other char are kept as given.
///
/// [`Password::parse`] and [`Password::from_utf8`] are its only constructors. `Debug` prints
/// `Password([REDACTED])`; it has no `Display`, `Clone` or serde impl.
pub struct Password(SecretString);

impl Password {
    /// Checks `value` against the password rule.
    ///
    /// # Errors
    ///
    /// [`CredentialError::InvalidInput`] with the first rule broken, in this order: `Empty`,
    /// `TooLong`, `LineBreak` / `Nul` (the first such byte). The refused value is dropped
    /// (zeroized) and appears in no error.
    pub fn parse(value: SecretString) -> Result<Self, CredentialError> {
        check(value.expose_secret().as_bytes())?;
        Ok(Self(value))
    }

    /// Checks `bytes` (as read from the Keychain) against the password rule.
    ///
    /// # Errors
    ///
    /// [`CredentialError::InvalidInput`] with `InvalidUtf8` first, then as [`Password::parse`].
    /// The bytes are zeroized on every refusal.
    pub fn from_utf8(bytes: Vec<u8>) -> Result<Self, CredentialError> {
        match String::from_utf8(bytes) {
            Ok(text) => Self::parse(SecretString::from(text)),
            Err(e) => {
                let mut bytes = e.into_bytes();
                bytes.zeroize();
                Err(CredentialError::InvalidInput(PasswordRule::InvalidUtf8))
            }
        }
    }

    /// The password as a [`SecretString`], for the connect flow.
    #[must_use]
    pub fn into_secret(self) -> SecretString {
        self.0
    }
}

impl ExposeSecret<str> for Password {
    fn expose_secret(&self) -> &str {
        self.0.expose_secret()
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password([REDACTED])")
    }
}

fn check(bytes: &[u8]) -> Result<(), CredentialError> {
    let refuse = |rule| Err(CredentialError::InvalidInput(rule));
    if bytes.is_empty() {
        return refuse(PasswordRule::Empty);
    }
    if bytes.len() > MAX_PASSWORD_BYTES {
        return refuse(PasswordRule::TooLong);
    }
    for &b in bytes {
        match b {
            b'\r' | b'\n' => return refuse(PasswordRule::LineBreak),
            0 => return refuse(PasswordRule::Nul),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const SECRET: &str = "PLANTED-SECRET-7f3a";

    fn rule(r: Result<Password, CredentialError>) -> PasswordRule {
        match r {
            Err(CredentialError::InvalidInput(rule)) => rule,
            other => panic!("expected InvalidInput, got {other:?}"),
        }
    }

    #[test]
    fn password_length_boundaries() {
        let euro = format!("{}a", "€".repeat(341));
        let accepted = [
            "a".to_owned(),
            "a".repeat(1024),
            "é".repeat(512),
            euro,
            " pw ".to_owned(),
            "  ".to_owned(),
            "\tpw".to_owned(),
        ];
        for ok in accepted {
            assert!(ok.len() <= 1024);
            let p = Password::from_utf8(ok.clone().into_bytes()).unwrap();
            assert_eq!(p.expose_secret().as_bytes(), ok.as_bytes());
            let p = Password::parse(SecretString::from(ok.clone())).unwrap();
            assert_eq!(p.into_secret().expose_secret(), ok);
        }
        assert_eq!(rule(Password::from_utf8(Vec::new())), PasswordRule::Empty);
        for long in ["a".repeat(1025), format!("{}a", "é".repeat(512))] {
            assert_eq!(long.len(), 1025);
            assert_eq!(
                rule(Password::from_utf8(long.into_bytes())),
                PasswordRule::TooLong
            );
        }
    }

    #[test]
    fn password_refused_shapes_table() {
        let shapes: [(&str, &[u8], PasswordRule); 9] = [
            ("lf", b"pwXQ\n", PasswordRule::LineBreak),
            ("only_lf", b"\n", PasswordRule::LineBreak),
            ("crlf", b"pwXQ\r\n", PasswordRule::LineBreak),
            ("cr", b"pwXQ\r", PasswordRule::LineBreak),
            ("nul", b"pwXQ\0w", PasswordRule::Nul),
            ("only_nul", b"\0", PasswordRule::Nul),
            (
                "invalid",
                &[0xff, b'p', b'w', b'X', b'Q'],
                PasswordRule::InvalidUtf8,
            ),
            (
                "truncated",
                &[b'p', b'w', b'X', b'Q', 0xc3],
                PasswordRule::InvalidUtf8,
            ),
            (
                "surrogate",
                &[0xed, 0xa0, 0x80, b'p', b'w'],
                PasswordRule::InvalidUtf8,
            ),
        ];
        for (name, bytes, expected) in shapes {
            let err = Password::from_utf8(bytes.to_vec()).unwrap_err();
            assert_eq!(err, CredentialError::InvalidInput(expected), "{name}");
            let text = format!("{err} {err:?}");
            assert!(!text.contains("pwXQ"), "{name}: {text}");
            assert!(!text.contains(['\n', '\r', '\0']), "{name}: {text}");
            assert!(!format!("{err:#?}").contains("pwXQ"), "{name}");
            if let Ok(s) = std::str::from_utf8(bytes) {
                let err = Password::parse(SecretString::from(s.to_owned())).unwrap_err();
                assert_eq!(err, CredentialError::InvalidInput(expected), "{name}");
            }
        }
    }

    #[test]
    fn password_debug_redacted() {
        let p = Password::parse(SecretString::from(SECRET.to_owned())).unwrap();
        assert_eq!(format!("{p:?}"), "Password([REDACTED])");
        assert_eq!(format!("{p:#?}"), "Password([REDACTED])");
        let payload = std::panic::catch_unwind(|| panic!("{p:?}")).unwrap_err();
        let msg = payload.downcast::<String>().unwrap();
        assert!(!msg.contains(SECRET), "{msg}");
    }

    proptest! {
        #[test]
        fn prop_password_accepts_exactly_the_rule(bytes in proptest::collection::vec(any::<u8>(), 0..1100)) {
            let valid = std::str::from_utf8(&bytes).is_ok()
                && !bytes.is_empty()
                && bytes.len() <= MAX_PASSWORD_BYTES
                && !bytes.iter().any(|b| matches!(b, b'\r' | b'\n' | 0));
            match Password::from_utf8(bytes.clone()) {
                Ok(p) => {
                    prop_assert!(valid);
                    prop_assert_eq!(p.expose_secret().as_bytes(), &bytes[..]);
                }
                Err(_) => prop_assert!(!valid),
            }
        }

        #[test]
        fn prop_valid_text_round_trips(s in "[^\r\n\u{0}]{1,300}") {
            prop_assume!(s.len() <= MAX_PASSWORD_BYTES);
            let p = Password::from_utf8(s.clone().into_bytes()).unwrap();
            prop_assert_eq!(p.expose_secret(), s.as_str());
        }
    }
}
