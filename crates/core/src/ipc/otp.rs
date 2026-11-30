//! The one-time code and the gateway's prompt label (task 018).
//!
//! [`OtpCode`]: the code the user types for a gateway's second factor. The rule (closed
//! allow-list): 1..=[`OTP_CODE_MAX`] bytes, each in `0x21..=0x7E` (printable ASCII without
//! space); every other byte (space, CR, LF, NUL, DEL, any non-ASCII byte) is refused.
//!
//! [`OtpLabel`]: the text openconnect printed for the field, as the dialog shows it. Built from
//! at most [`LABEL_SOURCE_MAX`] bytes of the prompt line, read as UTF-8 (invalid sequences
//! become U+FFFD): a CSI sequence (`ESC [` up to its final byte `0x40..=0x7E`) is dropped whole,
//! an `ESC` and the char after it are dropped; then a char is kept only when it is printable
//! ASCII `0x20..=0x7E` or `char::is_alphanumeric` (closed allow-list); every other char is
//! dropped ([`filter_line`]); the result is cut to [`OTP_LABEL_MAX`] chars. Its `Deserialize`
//! accepts only a non-empty string of at most [`OTP_LABEL_MAX`] chars that are all on that
//! allow-list. The prompt's kind is read from the uncut [`filter_line`] text, never from the
//! label (`openconnect::prompt`).

use std::fmt;

use secrecy::{ExposeSecret, SecretString};
use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

/// The most bytes a code holds.
pub const OTP_CODE_MAX: usize = 64;
/// The most chars a label holds.
pub const OTP_LABEL_MAX: usize = 80;
/// The most bytes of a prompt line a label is built from.
pub const LABEL_SOURCE_MAX: usize = 1024;

/// Why a code was refused (closed list). It names the rule, never the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum OtpRule {
    /// Zero bytes.
    #[error("empty")]
    Empty,
    /// More than [`OTP_CODE_MAX`] bytes.
    #[error("longer than 64 bytes")]
    TooLong,
    /// Holds a byte outside `0x21..=0x7E`.
    #[error("contains a byte outside printable ASCII without space")]
    NotAllowed,
}

/// Checks `bytes` against the code rule; the first rule broken, in this order: `Empty`,
/// `TooLong`, `NotAllowed`.
///
/// # Errors
///
/// The [`OtpRule`] broken.
pub const fn check_code(bytes: &[u8]) -> Result<(), OtpRule> {
    if bytes.is_empty() {
        return Err(OtpRule::Empty);
    }
    if bytes.len() > OTP_CODE_MAX {
        return Err(OtpRule::TooLong);
    }
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] < 0x21 || bytes[i] > 0x7E {
            return Err(OtpRule::NotAllowed);
        }
        i += 1;
    }
    Ok(())
}

/// A one-time code that passed the code rule (see the module docs).
///
/// [`OtpCode::parse`] and its `Deserialize` are its only constructors. `Debug` prints
/// `OtpCode([REDACTED])`; it has no `Display` and no `Clone`. `Serialize` writes the value (the
/// Agent's `ProvideOtp` frame needs it).
pub struct OtpCode(SecretString);

impl OtpCode {
    /// Checks `value` against the code rule.
    ///
    /// # Errors
    ///
    /// The [`OtpRule`] broken; the refused value is dropped (zeroized).
    pub fn parse(value: SecretString) -> Result<Self, OtpRule> {
        check_code(value.expose_secret().as_bytes())?;
        Ok(Self(value))
    }
}

impl ExposeSecret<str> for OtpCode {
    fn expose_secret(&self) -> &str {
        self.0.expose_secret()
    }
}

impl fmt::Debug for OtpCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OtpCode([REDACTED])")
    }
}

/// Compares lengths, then XOR-folds every byte with no early exit. Used by tests.
impl PartialEq for OtpCode {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (
            self.expose_secret().as_bytes(),
            other.expose_secret().as_bytes(),
        );
        a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
    }
}

impl Eq for OtpCode {}

impl Serialize for OtpCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.expose_secret())
    }
}

struct CodeVisitor;

impl Visitor<'_> for CodeVisitor {
    type Value = OtpCode;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a one-time code string")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<OtpCode, E> {
        self.visit_string(v.to_owned())
    }

    /// Takes the deserializer's `String` into a [`SecretString`]; a refusal drops (zeroizes)
    /// it, and the error holds no part of it.
    fn visit_string<E: de::Error>(self, owned: String) -> Result<OtpCode, E> {
        OtpCode::parse(SecretString::from(owned)).map_err(|_| E::custom("code refused"))
    }
}

impl<'de> Deserialize<'de> for OtpCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(CodeVisitor)
    }
}

/// Whether `c` may appear in a label (the module docs' allow-list).
#[must_use]
pub fn label_char_allowed(c: char) -> bool {
    matches!(c, ' '..='~') || (!c.is_ascii() && c.is_alphanumeric())
}

/// The filtered text of a prompt line's first [`LABEL_SOURCE_MAX`] bytes (the module docs'
/// steps, without the cut to [`OTP_LABEL_MAX`] chars): the label is its first chars, and
/// `PromptKind::of_line` classifies all of it.
#[must_use]
pub fn filter_line(line: &[u8]) -> String {
    let src = &line[..line.len().min(LABEL_SOURCE_MAX)];
    let text = String::from_utf8_lossy(src);
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.next() == Some('[') {
                for f in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&f) {
                        break;
                    }
                }
            }
            continue;
        }
        if label_char_allowed(c) {
            out.push(c);
        }
    }
    out
}

/// A prompt label as the dialog shows it (see the module docs). `Debug` prints the char count
/// only.
#[derive(Clone, PartialEq, Eq)]
pub struct OtpLabel(String);

impl OtpLabel {
    /// The label of a prompt line: [`filter_line`] of it, cut to [`OTP_LABEL_MAX`] chars;
    /// `None` when nothing is left after filtering.
    #[must_use]
    pub fn from_line(line: &[u8]) -> Option<Self> {
        let out: String = filter_line(line).chars().take(OTP_LABEL_MAX).collect();
        if out.is_empty() {
            None
        } else {
            Some(Self(out))
        }
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for OtpLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OtpLabel([redacted; {} chars])", self.0.chars().count())
    }
}

impl Serialize for OtpLabel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for OtpLabel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        let n = s.chars().count();
        if n == 0 || n > OTP_LABEL_MAX || !s.chars().all(label_char_allowed) {
            return Err(de::Error::custom("label refused"));
        }
        Ok(Self(s))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const PLANTED: &str = "PLANTED-otp-018";

    fn code(s: &str) -> Result<OtpCode, OtpRule> {
        OtpCode::parse(SecretString::from(s.to_owned()))
    }

    /// T01: the code rule's rows; `Debug` is redacted.
    #[test]
    fn code_rule_rows() {
        let a64 = "a".repeat(64);
        for ok in ["1", a64.as_str(), "!~", "123456", PLANTED] {
            assert!(code(ok).is_ok(), "{ok}");
        }
        let a65 = "a".repeat(65);
        let rows: [(&str, OtpRule); 10] = [
            ("", OtpRule::Empty),
            (&a65, OtpRule::TooLong),
            ("12 34", OtpRule::NotAllowed),
            ("12\r", OtpRule::NotAllowed),
            ("12\n", OtpRule::NotAllowed),
            ("12\0", OtpRule::NotAllowed),
            ("12\x7f", OtpRule::NotAllowed),
            ("12é", OtpRule::NotAllowed),
            ("\t1", OtpRule::NotAllowed),
            (" ", OtpRule::NotAllowed),
        ];
        for (input, rule) in rows {
            assert_eq!(code(input).err(), Some(rule), "{input:?}");
        }
        let c = code(PLANTED).unwrap();
        assert_eq!(format!("{c:?}"), "OtpCode([REDACTED])");
        assert_eq!(format!("{c:#?}"), "OtpCode([REDACTED])");
        assert_eq!(c.expose_secret(), PLANTED);
    }

    proptest! {
        /// T02: `parse` accepts exactly the rule's strings; a refusal holds no input text.
        #[test]
        fn proptest_code_rule(s in ".{0,80}") {
            let want = !s.is_empty()
                && s.len() <= OTP_CODE_MAX
                && s.bytes().all(|b| (0x21..=0x7E).contains(&b));
            match code(&s) {
                Ok(_) => prop_assert!(want),
                Err(rule) => {
                    prop_assert!(!want);
                    let text = format!("{rule:?} {rule}");
                    if s.len() >= 4 {
                        prop_assert!(!text.contains(&s));
                    }
                }
            }
        }

        /// T04: every label char is on the allow-list; ≤ 80 chars; non-empty with a `:`.
        #[test]
        fn proptest_label_allow_list(
            bytes in proptest::collection::vec(any::<u8>(), 0..2000),
            chars in proptest::collection::vec(any::<char>(), 0..200),
        ) {
            for mut line in [bytes, chars.iter().collect::<String>().into_bytes()] {
                line.push(b':');
                let label = OtpLabel::from_line(&line);
                if let Some(l) = label {
                    prop_assert!(l.as_str().chars().count() <= OTP_LABEL_MAX);
                    prop_assert!(l.as_str().chars().all(label_char_allowed));
                    prop_assert!(!l.as_str().is_empty());
                }
            }
        }
    }

    fn label(bytes: &[u8]) -> String {
        OtpLabel::from_line(bytes).unwrap().as_str().to_owned()
    }

    /// T03: the hostile label shapes of §8 / §8b.
    #[test]
    fn label_shapes() {
        let mut long = vec![b'a'; 10 * 1024];
        long.push(b':');
        let rows: [(&[u8], String); 9] = [
            (b"Verification code: ", "Verification code: ".into()),
            (&long, "a".repeat(80)),
            (b"\x1b[31mCode:\x1b[0m ", "Code: ".into()),
            (b"Co\0de:", "Code:".into()),
            ("\u{202E}edoC:".as_bytes(), "edoC:".into()),
            ("\u{200B}Code:".as_bytes(), "Code:".into()),
            ("\u{9b}31mCode:".as_bytes(), "31mCode:".into()),
            ("Bestätigungscode:".as_bytes(), "Bestätigungscode:".into()),
            (b"\"x\":", "\"x\":".into()),
        ];
        for (input, want) in rows {
            let got = label(input);
            assert_eq!(got, want, "{:?}", String::from_utf8_lossy(input));
            assert!(got.chars().count() <= OTP_LABEL_MAX);
        }
        assert!(OtpLabel::from_line(b"\x1b[0m").is_none());
        assert!(OtpLabel::from_line(b"").is_none());
    }

    /// T05: decoding re-checks the rule.
    #[test]
    fn label_decode_rechecks() {
        let ok = format!("\"{}\"", "a".repeat(80));
        assert!(serde_json::from_str::<OtpLabel>(&ok).is_ok());
        for bad in [
            format!("\"{}\"", "a".repeat(81)),
            "\"\\u202e\"".to_owned(),
            "\"\\u001b[31m\"".to_owned(),
            "\"\"".to_owned(),
            "\"a\\u0000\"".to_owned(),
            "1".to_owned(),
        ] {
            assert!(serde_json::from_str::<OtpLabel>(&bad).is_err(), "{bad}");
        }
    }

    /// T06 (label part): `Debug` holds the count, not the text.
    #[test]
    fn label_debug_redacted() {
        let l = OtpLabel::from_line(b"PLANTED-label-018:").unwrap();
        let text = format!("{l:?} {l:#?}");
        assert!(!text.contains("PLANTED"), "{text}");
        assert!(text.contains("18 chars"), "{text}");
    }

    /// T01 (wire): a refused code fails to decode with no part of it in the error.
    #[test]
    fn code_decode_refuses() {
        assert!(serde_json::from_str::<OtpCode>("\"123456\"").is_ok());
        for bad in ["\"\"", "\"12 34\"", "\"12\\n\"", "1", "null"] {
            let e = serde_json::from_str::<OtpCode>(bad).unwrap_err();
            assert!(!e.to_string().contains("12 34"), "{bad}");
        }
    }
}
