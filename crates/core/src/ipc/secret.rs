//! The secret a `Connect` carries to the Helper.
//!
//! [`Secret`] is a closed enum (externally tagged on the wire: `{"Password":"…"}`); task 008 adds
//! the Session cookie. [`WirePassword`] holds the VPN password as a [`SecretString`] that passed
//! the password rule: valid UTF-8 (a JSON string is UTF-8 by construction), 1..=1024 bytes, no
//! CR, LF or NUL byte; leading and trailing spaces are kept. The rule and its refusal order copy
//! task 004's `Password` rule (task 006 Known limit 6: one of the two is replaced by the other).

use std::fmt;

use secrecy::zeroize::Zeroize;
use secrecy::{ExposeSecret, SecretString};
use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

/// The most bytes a password holds (UTF-8 encoded).
pub const MAX_WIRE_PASSWORD_BYTES: usize = 1024;

/// Why a password was refused (closed list). It names the rule, never the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PasswordRule {
    /// Zero bytes.
    Empty,
    /// More than [`MAX_WIRE_PASSWORD_BYTES`] bytes.
    TooLong,
    /// Holds a CR (0x0D) or LF (0x0A) byte.
    LineBreak,
    /// Holds a NUL (0x00) byte.
    Nul,
}

/// Checks `bytes` against the password rule; the first rule broken, in this order: `Empty`,
/// `TooLong`, then `LineBreak` / `Nul` for the first such byte.
fn check(bytes: &[u8]) -> Result<(), PasswordRule> {
    if bytes.is_empty() {
        return Err(PasswordRule::Empty);
    }
    if bytes.len() > MAX_WIRE_PASSWORD_BYTES {
        return Err(PasswordRule::TooLong);
    }
    for &b in bytes {
        match b {
            b'\r' | b'\n' => return Err(PasswordRule::LineBreak),
            0 => return Err(PasswordRule::Nul),
            _ => {}
        }
    }
    Ok(())
}

/// The VPN password as it travels from the Agent to the Helper.
///
/// [`WirePassword::parse`] and its `Deserialize` are its only constructors. `Debug` prints
/// `WirePassword([REDACTED])`; it has no `Display` and no `Clone`. `Serialize` writes the value
/// (the Agent's `Connect` frame needs it).
pub struct WirePassword(SecretString);

impl WirePassword {
    /// Checks `value` against the password rule.
    ///
    /// # Errors
    ///
    /// The first [`PasswordRule`] broken; the refused value is dropped (zeroized).
    pub fn parse(value: SecretString) -> Result<Self, PasswordRule> {
        check(value.expose_secret().as_bytes())?;
        Ok(Self(value))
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
            self.0.expose_secret().as_bytes(),
            other.0.expose_secret().as_bytes(),
        );
        a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
    }
}

impl Eq for WirePassword {}

impl Serialize for WirePassword {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0.expose_secret())
    }
}

struct PasswordVisitor;

impl Visitor<'_> for PasswordVisitor {
    type Value = WirePassword;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a password string")
    }

    /// Copies the string once into an exactly-sized `String`; on a refusal that copy is zeroized
    /// before the error returns, and the error holds no part of it.
    #[allow(
        clippy::unnecessary_to_owned,
        reason = "the one owned copy that becomes the secret"
    )]
    fn visit_str<E: de::Error>(self, v: &str) -> Result<WirePassword, E> {
        self.visit_string(v.to_owned())
    }

    /// Takes the deserializer's own `String` (no copy); zeroized on a refusal.
    fn visit_string<E: de::Error>(self, mut owned: String) -> Result<WirePassword, E> {
        if check(owned.as_bytes()).is_err() {
            owned.zeroize();
            return Err(E::custom("password refused"));
        }
        Ok(WirePassword(SecretString::from(owned)))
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<WirePassword, PasswordRule> {
        WirePassword::parse(SecretString::from(s))
    }

    /// T05: the password rule, row for row with task 004's.
    #[test]
    fn password_rule_table() {
        let four_byte = "😀".repeat(256);
        assert_eq!(four_byte.len(), 1024);
        let accepted = [
            "a".to_owned(),
            "a".repeat(1024),
            four_byte,
            " pw ".to_owned(),
            "tab\there".to_owned(),
        ];
        for v in &accepted {
            let p = parse(v).unwrap();
            assert_eq!(p.expose_secret(), v.as_str());
        }
        let refused: Vec<(String, PasswordRule)> = vec![
            (String::new(), PasswordRule::Empty),
            ("a".repeat(1025), PasswordRule::TooLong),
            (format!("{}é", "a".repeat(1023)), PasswordRule::TooLong),
            (format!("{}\n", "a".repeat(2047)), PasswordRule::TooLong),
            ("\rab".into(), PasswordRule::LineBreak),
            ("a\rb".into(), PasswordRule::LineBreak),
            ("ab\r".into(), PasswordRule::LineBreak),
            ("\nab".into(), PasswordRule::LineBreak),
            ("a\nb".into(), PasswordRule::LineBreak),
            ("ab\n".into(), PasswordRule::LineBreak),
            ("\n".into(), PasswordRule::LineBreak),
            ("\0ab".into(), PasswordRule::Nul),
            ("a\0b".into(), PasswordRule::Nul),
            ("ab\0".into(), PasswordRule::Nul),
        ];
        for (v, rule) in refused {
            assert_eq!(parse(&v).err(), Some(rule), "{:?}", v.len());
        }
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
        let long = format!("\"{}\"", "a".repeat(1025));
        assert!(serde_json::from_str::<WirePassword>(&long).is_err());
        let s = Secret::Password(parse("x").unwrap());
        assert_eq!(serde_json::to_string(&s).unwrap(), r#"{"Password":"x"}"#);
    }

    #[test]
    fn debug_redacts_and_eq_compares_values() {
        let p = parse("PLANTED-pw-006").unwrap();
        assert_eq!(format!("{p:?}"), "WirePassword([REDACTED])");
        let s = Secret::Password(parse("PLANTED-pw-006").unwrap());
        assert_eq!(format!("{s:?}"), "Password(WirePassword([REDACTED]))");
        assert_eq!(p, parse("PLANTED-pw-006").unwrap());
        assert_ne!(p, parse("PLANTED-pw-007").unwrap());
        assert_ne!(p, parse("PLANTED-pw-0066").unwrap());
    }
}
