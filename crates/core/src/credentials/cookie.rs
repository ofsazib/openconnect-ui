//! The Session cookie: a [`SecretString`] that passed the cookie value rule (task 008).
//!
//! The rule: 1..=[`MAX_COOKIE_BYTES`] bytes, each in `0x20..=0x7E` except `'` (0x27) and `"`
//! (0x22), and neither the first nor the last byte a space (0x20). openconnect 9.21's cookies for
//! f5 (`MRHSession=…; F5_ST=…`) and nc (`DSID=…; DSFirst=…; …`) hold inner spaces and pass.

use std::fmt;

use secrecy::zeroize::Zeroize;
use secrecy::{ExposeSecret, SecretString};
use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

/// The most bytes a Session cookie holds.
pub const MAX_COOKIE_BYTES: usize = 4096;

/// Why a cookie value was refused (closed list). It names the rule, never the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum CookieRule {
    /// Zero bytes.
    #[error("empty")]
    Empty,
    /// More than [`MAX_COOKIE_BYTES`] bytes.
    #[error("longer than 4096 bytes")]
    TooLong,
    /// Holds a byte outside `0x20..=0x7E`, or a `'` or `"`.
    #[error("contains a byte outside the cookie set")]
    ForbiddenByte,
    /// Starts or ends with a space.
    #[error("starts or ends with a space")]
    EdgeSpace,
}

/// Checks `bytes` against the cookie rule; the first rule broken, in this order: `Empty`,
/// `TooLong`, `ForbiddenByte`, `EdgeSpace`.
///
/// # Errors
///
/// The [`CookieRule`] broken.
pub fn check_cookie(bytes: &[u8]) -> Result<(), CookieRule> {
    if bytes.is_empty() {
        return Err(CookieRule::Empty);
    }
    if bytes.len() > MAX_COOKIE_BYTES {
        return Err(CookieRule::TooLong);
    }
    if !bytes
        .iter()
        .all(|&b| (0x20..=0x7E).contains(&b) && b != b'\'' && b != b'"')
    {
        return Err(CookieRule::ForbiddenByte);
    }
    if bytes.first() == Some(&b' ') || bytes.last() == Some(&b' ') {
        return Err(CookieRule::EdgeSpace);
    }
    Ok(())
}

/// A Session cookie that passed the cookie rule (see the module docs).
///
/// [`SessionCookie::parse`], [`SessionCookie::from_bytes`], [`SessionCookie::from_vec`] and its
/// `Deserialize` are its only constructors. `Debug` prints `SessionCookie([REDACTED])`; it has no
/// `Display`. `Clone` makes a second zeroize-on-drop copy (the Helper sends one per subscriber).
/// `Serialize` writes the value (the `CookieIssued` and `Connect` frames need it).
pub struct SessionCookie(SecretString);

#[cfg(any(test, feature = "test-counters"))]
static LIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many [`SessionCookie`] values exist in this process now (tests only).
#[cfg(any(test, feature = "test-counters"))]
#[must_use]
pub fn live_cookies() -> usize {
    LIVE.load(std::sync::atomic::Ordering::SeqCst)
}

impl SessionCookie {
    fn new(value: SecretString) -> Self {
        #[cfg(any(test, feature = "test-counters"))]
        LIVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self(value)
    }

    /// Checks `value` against the cookie rule.
    ///
    /// # Errors
    ///
    /// The [`CookieRule`] broken; the refused value is dropped (zeroized).
    pub fn parse(value: SecretString) -> Result<Self, CookieRule> {
        check_cookie(value.expose_secret().as_bytes())?;
        Ok(Self::new(value))
    }

    /// Checks `bytes` against the rule, then copies them once into the secret.
    ///
    /// # Errors
    ///
    /// The [`CookieRule`] broken; nothing is copied.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CookieRule> {
        check_cookie(bytes)?;
        // The rule admits ASCII only, so the bytes are valid UTF-8.
        let text = std::str::from_utf8(bytes).map_err(|_| CookieRule::ForbiddenByte)?;
        Ok(Self::new(SecretString::from(text.to_owned())))
    }

    /// Takes `bytes` (as read from the Keychain) after the rule; they are zeroized on a refusal.
    ///
    /// # Errors
    ///
    /// The [`CookieRule`] broken.
    pub fn from_vec(mut bytes: Vec<u8>) -> Result<Self, CookieRule> {
        if let Err(rule) = check_cookie(&bytes) {
            bytes.zeroize();
            return Err(rule);
        }
        match String::from_utf8(bytes) {
            Ok(text) => Ok(Self::new(SecretString::from(text))),
            Err(e) => {
                e.into_bytes().zeroize();
                Err(CookieRule::ForbiddenByte)
            }
        }
    }
}

impl Drop for SessionCookie {
    fn drop(&mut self) {
        #[cfg(any(test, feature = "test-counters"))]
        LIVE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Clone for SessionCookie {
    fn clone(&self) -> Self {
        Self::new(self.0.clone())
    }
}

impl ExposeSecret<str> for SessionCookie {
    fn expose_secret(&self) -> &str {
        self.0.expose_secret()
    }
}

impl fmt::Debug for SessionCookie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionCookie([REDACTED])")
    }
}

/// Compares lengths, then XOR-folds every byte with no early exit inside the bytes. Used by
/// tests; no decision compares cookies.
impl PartialEq for SessionCookie {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (
            self.expose_secret().as_bytes(),
            other.expose_secret().as_bytes(),
        );
        a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
    }
}

impl Eq for SessionCookie {}

impl Serialize for SessionCookie {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.expose_secret())
    }
}

struct CookieVisitor;

impl Visitor<'_> for CookieVisitor {
    type Value = SessionCookie;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a session cookie string")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<SessionCookie, E> {
        SessionCookie::from_bytes(v.as_bytes()).map_err(|_| E::custom("session cookie refused"))
    }

    fn visit_string<E: de::Error>(self, owned: String) -> Result<SessionCookie, E> {
        SessionCookie::parse(SecretString::from(owned))
            .map_err(|_| E::custom("session cookie refused"))
    }
}

impl<'de> Deserialize<'de> for SessionCookie {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(CookieVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const PLANTED: &str = "PLANTED-cookie-8e2c";

    fn allowed_inner(b: u8) -> bool {
        (0x20..=0x7E).contains(&b) && b != b'\'' && b != b'"'
    }

    /// T09: every byte in the middle, at the start and at the end of a 3-byte value.
    #[test]
    fn rule_table() {
        let mut accepted_inner = 0;
        for b in 0..=255u8 {
            let mid = [b'a', b, b'z'];
            let want = if allowed_inner(b) {
                accepted_inner += 1;
                Ok(())
            } else {
                Err(CookieRule::ForbiddenByte)
            };
            assert_eq!(check_cookie(&mid), want, "mid {b:#x}");
            let edge_want = if b == b' ' {
                Err(CookieRule::EdgeSpace)
            } else {
                want
            };
            assert_eq!(check_cookie(&[b, b'a', b'z']), edge_want, "start {b:#x}");
            assert_eq!(check_cookie(&[b'a', b'z', b]), edge_want, "end {b:#x}");
        }
        assert_eq!(accepted_inner, 93);
        assert_eq!(check_cookie(b""), Err(CookieRule::Empty));
        assert_eq!(check_cookie(&[b'a'; 4096]), Ok(()));
        assert_eq!(check_cookie(&[b'a'; 4097]), Err(CookieRule::TooLong));
        assert_eq!(check_cookie(b"v"), Ok(()));
        assert_eq!(check_cookie(b" "), Err(CookieRule::EdgeSpace));
        for ok in [
            "MRHSession=a; F5_ST=b",
            "DSID=a; DSFirst=b; DSLast=c",
            "v trailing",
            "webvpn=AB12@3@CD",
            "authcookie=a%20b&portal=p&user=u",
            "SVPNCOOKIE=abc+/=",
        ] {
            assert_eq!(check_cookie(ok.as_bytes()), Ok(()), "{ok}");
        }
        for (bad, rule) in [
            (" v", CookieRule::EdgeSpace),
            ("v ", CookieRule::EdgeSpace),
            ("a'b", CookieRule::ForbiddenByte),
            ("\"v\"", CookieRule::ForbiddenByte),
            ("vé", CookieRule::ForbiddenByte),
            ("v\r", CookieRule::ForbiddenByte),
            ("v\0", CookieRule::ForbiddenByte),
            ("v\x7f", CookieRule::ForbiddenByte),
            ("\x1b[0mv", CookieRule::ForbiddenByte),
        ] {
            assert_eq!(check_cookie(bad.as_bytes()), Err(rule), "{bad:?}");
        }
    }

    #[test]
    fn constructors_apply_the_rule() {
        assert!(SessionCookie::parse(SecretString::from(" v")).is_err());
        assert_eq!(
            SessionCookie::from_vec(b"a b".to_vec())
                .unwrap()
                .expose_secret(),
            "a b"
        );
        assert_eq!(
            SessionCookie::from_vec(vec![0xff, b'a']).unwrap_err(),
            CookieRule::ForbiddenByte
        );
        assert_eq!(
            SessionCookie::from_bytes(b"").unwrap_err(),
            CookieRule::Empty
        );
    }

    /// T09: serde applies the rule on both visit paths.
    #[test]
    fn serde_applies_rule() {
        let c: SessionCookie = serde_json::from_str(r#""a\\b c""#).unwrap();
        assert_eq!(c.expose_secret(), "a\\b c");
        assert_eq!(serde_json::to_string(&c).unwrap(), r#""a\\b c""#);
        for bad in [
            r#""""#,
            r#"" v""#,
            r#""a'b""#,
            r#""é""#,
            r#""a\nb""#,
            "1",
            "null",
        ] {
            assert!(serde_json::from_str::<SessionCookie>(bad).is_err(), "{bad}");
        }
        let long = format!("\"{}\"", "a".repeat(4097));
        assert!(serde_json::from_str::<SessionCookie>(&long).is_err());
        let reader = std::io::Cursor::new(br#""abc""#.to_vec());
        let c: SessionCookie = serde_json::from_reader(reader).unwrap();
        assert_eq!(c.expose_secret(), "abc");
    }

    /// T09 / T29: `Debug` and the errors hold no value; `PartialEq` compares values.
    #[test]
    fn debug_redacts_and_errors_hold_no_value() {
        let c = SessionCookie::from_bytes(PLANTED.as_bytes()).unwrap();
        assert_eq!(format!("{c:?}"), "SessionCookie([REDACTED])");
        assert_eq!(format!("{c:#?}"), "SessionCookie([REDACTED])");
        assert_eq!(c, c.clone());
        assert_ne!(
            c,
            SessionCookie::from_bytes(b"PLANTED-cookie-8e2d").unwrap()
        );
        assert_ne!(c, SessionCookie::from_bytes(b"PLANTED-cookie-8e2").unwrap());
        for rule in [
            CookieRule::Empty,
            CookieRule::TooLong,
            CookieRule::ForbiddenByte,
            CookieRule::EdgeSpace,
        ] {
            let text = format!("{rule} {rule:?}");
            assert!(!text.contains(PLANTED));
        }
        let err = serde_json::from_str::<SessionCookie>(r#"" PLANTED-cookie-8e2c""#).unwrap_err();
        assert!(!err.to_string().contains("PLANTED"), "{err}");
    }

    /// The live counter follows constructors, clones and drops.
    #[test]
    fn live_counter_tracks_values() {
        let before = live_cookies();
        let a = SessionCookie::from_bytes(b"x").unwrap();
        let b = a.clone();
        assert_eq!(live_cookies(), before + 2);
        drop(a);
        drop(b);
        assert_eq!(live_cookies(), before);
    }

    proptest! {
        /// T09: any value passing the rule round-trips through JSON.
        #[test]
        fn prop_json_round_trip(s in "[!#-&(-~]([ !#-&(-~]{0,200}[!#-&(-~])?") {
            let c = SessionCookie::from_bytes(s.as_bytes()).unwrap();
            let json = serde_json::to_string(&c).unwrap();
            let back: SessionCookie = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(back.expose_secret(), s.as_str());
        }

        /// The rule accepts exactly its byte set.
        #[test]
        fn prop_rule_matches_definition(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
            let valid = !bytes.is_empty()
                && bytes.iter().all(|&b| allowed_inner(b))
                && bytes[0] != b' '
                && bytes[bytes.len() - 1] != b' ';
            prop_assert_eq!(check_cookie(&bytes).is_ok(), valid);
        }
    }
}
