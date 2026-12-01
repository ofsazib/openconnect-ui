//! The secret a `Connect` carries to the Helper.
//!
//! [`Secret`] is a closed enum, externally tagged on the wire: `{"Password":"…"}` or
//! `{"Cookie":"…"}` (the Session cookie, task 008, checked by [`SessionCookie`]'s rule). Any other
//! key, two keys, or a value its rule refuses fails to decode. [`WirePassword`] holds a
//! [`Password`] (task 004): it passes exactly
//! [`Password::parse`]'s rule (non-empty, at most 1024 UTF-8 bytes, no CR, LF or NUL; spaces
//! kept), which this module calls instead of keeping a rule of its own.

use std::fmt;

use secrecy::{ExposeSecret, SecretString};
use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

use crate::credentials::{CredentialError, Password, SessionCookie};

/// The VPN password as it travels from the Agent to the Helper.
///
/// [`WirePassword::parse`] and its `Deserialize` are its only constructors. `Debug` prints
/// `WirePassword([REDACTED])`; it has no `Display` and no `Clone`. `Serialize` writes the value
/// (the Agent's `Connect` frame needs it).
pub struct WirePassword(Password);

impl WirePassword {
    /// Checks `value` with [`Password::parse`].
    ///
    /// # Errors
    ///
    /// [`Password::parse`]'s error (`InvalidInput` with the first rule broken); the refused value
    /// is dropped (zeroized).
    pub fn parse(value: SecretString) -> Result<Self, CredentialError> {
        Password::parse(value).map(Self)
    }
}

impl From<Password> for WirePassword {
    fn from(p: Password) -> Self {
        Self(p)
    }
}

impl ExposeSecret<str> for WirePassword {
    fn expose_secret(&self) -> &str {
        self.0.expose_secret()
    }
}

impl fmt::Debug for WirePassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WirePassword([REDACTED])")
    }
}

/// Compares lengths, then XOR-folds every byte with no early exit inside the bytes. Used by
/// tests; the Helper makes no decision by comparing passwords.
impl PartialEq for WirePassword {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (
            self.expose_secret().as_bytes(),
            other.expose_secret().as_bytes(),
        );
        a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
    }
}

impl Eq for WirePassword {}

impl Serialize for WirePassword {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.expose_secret())
    }
}

struct PasswordVisitor;

impl Visitor<'_> for PasswordVisitor {
    type Value = WirePassword;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a password string")
    }

    /// Copies the string once into an exactly-sized `String`, then as [`Self::visit_string`].
    fn visit_str<E: de::Error>(self, v: &str) -> Result<WirePassword, E> {
        self.visit_string(v.to_owned())
    }

    /// Takes the deserializer's own `String` (no copy) into a [`SecretString`]; a refusal drops
    /// (zeroizes) it, and the error holds no part of it.
    fn visit_string<E: de::Error>(self, owned: String) -> Result<WirePassword, E> {
        WirePassword::parse(SecretString::from(owned)).map_err(|_| E::custom("password refused"))
    }
}

impl<'de> Deserialize<'de> for WirePassword {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(PasswordVisitor)
    }
}

/// The secret openconnect reads on stdin (closed list).
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Secret {
    /// The VPN password (`--passwd-on-stdin`).
    Password(WirePassword),
    /// A Session cookie (`--cookie-on-stdin`).
    Cookie(SessionCookie),
}

impl Secret {
    /// Which stdin flag openconnect runs with for this secret (exhaustive: no default arm).
    #[must_use]
    pub const fn auth(&self) -> crate::openconnect::AuthInput {
        match self {
            Self::Password(_) => crate::openconnect::AuthInput::Password,
            Self::Cookie(_) => crate::openconnect::AuthInput::Cookie,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::PasswordRule;

    fn rows() -> Vec<String> {
        let mut long_lf = "a".repeat(2048);
        long_lf.replace_range(1000..1001, "\n");
        vec![
            "a".to_owned(),
            "a".repeat(1024),
            "😀".repeat(256),
            " pw ".to_owned(),
            "tab\there".to_owned(),
            String::new(),
            "a".repeat(1025),
            format!("{}é", "a".repeat(1023)),
            long_lf,
            "\rab".into(),
            "a\rb".into(),
            "ab\r".into(),
            "\nab".into(),
            "a\nb".into(),
            "ab\n".into(),
            "\n".into(),
            "a\r\nb".into(),
            "\0ab".into(),
            "a\0b".into(),
            "ab\0".into(),
        ]
    }

    /// T05: the IPC refusal is `Password::parse`'s refusal, row for row (task 004's rule), both
    /// for `WirePassword::parse` and through the JSON decoder.
    #[test]
    fn wire_password_matches_password_rule() {
        let mut refused = 0;
        for v in rows() {
            let want = Password::parse(SecretString::from(v.clone()))
                .map(|p| p.expose_secret().to_owned());
            let got = WirePassword::parse(SecretString::from(v.clone()))
                .map(|p| p.expose_secret().to_owned());
            assert_eq!(got, want, "len {}", v.len());
            let json = serde_json::to_string(&v).unwrap();
            let decoded = serde_json::from_str::<WirePassword>(&json)
                .map(|p| p.expose_secret().to_owned())
                .ok();
            assert_eq!(decoded, want.as_ref().ok().cloned(), "len {}", v.len());
            refused += usize::from(want.is_err());
        }
        assert_eq!(refused, 15);
        let rule = |v: &str| WirePassword::parse(SecretString::from(v)).err();
        assert_eq!(
            rule(""),
            Some(CredentialError::InvalidInput(PasswordRule::Empty))
        );
        assert_eq!(
            rule(&"a".repeat(1025)),
            Some(CredentialError::InvalidInput(PasswordRule::TooLong))
        );
        assert_eq!(
            rule("a\nb"),
            Some(CredentialError::InvalidInput(PasswordRule::LineBreak))
        );
        assert_eq!(
            rule("a\0b"),
            Some(CredentialError::InvalidInput(PasswordRule::Nul))
        );
    }

    #[test]
    fn serde_applies_the_rule() {
        let ok: WirePassword = serde_json::from_str(r#"" pw\"\\é ""#).unwrap();
        assert_eq!(ok.expose_secret(), " pw\"\\é ");
        for bad in [
            r#""""#,
            r#""a\nb""#,
            r#""a\u0000b""#,
            r#""a\rb""#,
            "1",
            "null",
        ] {
            assert!(serde_json::from_str::<WirePassword>(bad).is_err(), "{bad}");
        }
        let s = Secret::Password(WirePassword::parse("x".into()).unwrap());
        assert_eq!(serde_json::to_string(&s).unwrap(), r#"{"Password":"x"}"#);
    }

    /// T30 (unit): the closed `Secret` shapes.
    #[test]
    fn secret_shapes() {
        let ok: Secret = serde_json::from_str(r#"{"Cookie":"a; b=c"}"#).unwrap();
        assert_eq!(
            ok,
            Secret::Cookie(SessionCookie::from_bytes(b"a; b=c").unwrap())
        );
        assert_eq!(
            serde_json::to_string(&ok).unwrap(),
            r#"{"Cookie":"a; b=c"}"#
        );
        assert_eq!(format!("{ok:?}"), "Cookie(SessionCookie([REDACTED]))");
        let long = format!(r#"{{"Cookie":"{}"}}"#, "a".repeat(4097));
        for bad in [
            r#"{"Cookie":""}"#,
            long.as_str(),
            r#"{"Cookie":" v"}"#,
            r#"{"Cookie":"a'b"}"#,
            r#"{"Cookie":"é"}"#,
            r#"{"Cookie":1}"#,
            r#"{"Cookie":null}"#,
            r#"{"Password":"x","Cookie":"y"}"#,
            r#"{"Totp":"x"}"#,
            r#"{"TestOnlyKind":"x"}"#,
            "{}",
            r#""Cookie""#,
        ] {
            assert!(serde_json::from_str::<Secret>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn debug_redacts_and_eq_compares_values() {
        let parse = |v: &str| WirePassword::parse(v.into()).unwrap();
        let p = parse("PLANTED-pw-006");
        assert_eq!(format!("{p:?}"), "WirePassword([REDACTED])");
        let s = Secret::Password(parse("PLANTED-pw-006"));
        assert_eq!(format!("{s:?}"), "Password(WirePassword([REDACTED]))");
        assert_eq!(p, parse("PLANTED-pw-006"));
        assert_ne!(p, parse("PLANTED-pw-007"));
        assert_ne!(p, parse("PLANTED-pw-0066"));
    }
}
