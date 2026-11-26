//! Prompt detection on openconnect's stderr (task 018).
//!
//! [`PromptTracker`] follows the current stderr line: its length, its first
//! [`LABEL_SOURCE_MAX`] bytes, its last two bytes, and whether its first byte was read before
//! the Helper began writing the secret (`before_secret`). A `\n` ends the line and resets it.
//! [`PromptTracker::armed`] is `true` for a partial line (at least one byte, no `\n` yet) whose
//! last byte is `:` or whose last two bytes are `: `; the Helper's stderr drain sends
//! [`PromptTracker::take`] once such a line has stayed unchanged for [`PROMPT_STALL`].
//!
//! [`PromptKind::of`] sorts a label into a closed, ordered list of kinds (the first match wins);
//! only [`PromptKind::Code`] is answered. It reads the label's tokens: the label lowercased
//! (ASCII) and split at every char that is not ASCII alphanumeric.
//!
//! | kind | rule |
//! | --- | --- |
//! | `CertQuestion` | the label starts with `Enter 'yes' to accept` (openconnect 9.21's C-locale text) |
//! | `SecretField` | a token `password`, `passwd` or `passphrase`, where a `password` token directly after `second` or `time` does not count (each `password` token is checked on its own) |
//! | `IdentityField` | a token `username`, `user`, `login`, `group`, `realm` or `domain` |
//! | `Code` | a token in [`CODE_TOKENS`], or the pair `second password` or `time password` |
//! | `Other` | every other label |

use std::time::Duration;

use secrecy::zeroize::Zeroize;

use crate::ipc::otp::{LABEL_SOURCE_MAX, OtpLabel};

/// How long a partial line ending in `:` / `: ` must stay unchanged to be a prompt.
pub const PROMPT_STALL: Duration = Duration::from_millis(500);

/// The start of openconnect 9.21's untrusted-certificate question (C locale).
pub const CERT_QUESTION: &str = "Enter 'yes' to accept";

/// The tokens that make a label a code prompt (closed list).
pub const CODE_TOKENS: [&str; 14] = [
    "code",
    "passcode",
    "tokencode",
    "otp",
    "totp",
    "onetimepassword",
    "token",
    "pin",
    "response",
    "verification",
    "challenge",
    "2fa",
    "mfa",
    "authenticator",
];

const SECRET_TOKENS: [&str; 3] = ["password", "passwd", "passphrase"];
const IDENTITY_TOKENS: [&str; 6] = ["username", "user", "login", "group", "realm", "domain"];
const PAIR_FIRST: [&str; 2] = ["second", "time"];

/// What a prompt asks for (closed list; see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PromptKind {
    /// openconnect's untrusted-certificate question.
    CertQuestion,
    /// A password or passphrase field.
    SecretField,
    /// A username, login, group, realm or domain field.
    IdentityField,
    /// A one-time code.
    Code,
    /// Anything else.
    Other,
}

impl PromptKind {
    /// The kind of `label` (the module docs' table, first match wins).
    #[must_use]
    pub fn of(label: &OtpLabel) -> Self {
        let text = label.as_str();
        if text.starts_with(CERT_QUESTION) {
            return Self::CertQuestion;
        }
        let lower = text.to_ascii_lowercase();
        let tokens: Vec<&str> = lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| !t.is_empty())
            .collect();
        let paired = |i: usize| i > 0 && PAIR_FIRST.contains(&tokens[i - 1]);
        let secret = tokens
            .iter()
            .enumerate()
            .any(|(i, t)| SECRET_TOKENS.contains(t) && !(*t == "password" && paired(i)));
        if secret {
            return Self::SecretField;
        }
        if tokens.iter().any(|t| IDENTITY_TOKENS.contains(t)) {
            return Self::IdentityField;
        }
        let pair = tokens
            .iter()
            .enumerate()
            .any(|(i, t)| *t == "password" && paired(i));
        if pair || tokens.iter().any(|t| CODE_TOKENS.contains(t)) {
            return Self::Code;
        }
        Self::Other
    }

    /// The kind, for logs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CertQuestion => "cert_question",
            Self::SecretField => "secret_field",
            Self::IdentityField => "identity_field",
            Self::Code => "code",
            Self::Other => "other",
        }
    }
}

/// A prompt openconnect printed on stderr. `Debug` prints the kind and flag, never the label.
#[derive(Clone, PartialEq, Eq)]
pub struct Prompt {
    /// The filtered label.
    pub label: OtpLabel,
    /// Its kind.
    pub kind: PromptKind,
    /// The line's first byte was read before the secret write began.
    pub before_secret: bool,
}

impl std::fmt::Debug for Prompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prompt")
            .field("label", &self.label)
            .field("kind", &self.kind)
            .field("before_secret", &self.before_secret)
            .finish()
    }
}

/// Follows the current stderr line; see the module docs.
pub struct PromptTracker {
    head: Box<[u8]>,
    head_len: usize,
    len: usize,
    last: [u8; 2],
    before_secret: bool,
}

impl std::fmt::Debug for PromptTracker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PromptTracker")
            .field("len", &self.len)
            .finish_non_exhaustive()
    }
}

impl Default for PromptTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl PromptTracker {
    /// A tracker with no partial line.
    #[must_use]
    pub fn new() -> Self {
        Self {
            head: vec![0; LABEL_SOURCE_MAX].into_boxed_slice(),
            head_len: 0,
            len: 0,
            last: [0; 2],
            before_secret: false,
        }
    }

    fn reset(&mut self) {
        self.head[..self.head_len].zeroize();
        self.head_len = 0;
        self.len = 0;
        self.last = [0; 2];
        self.before_secret = false;
    }

    /// Feeds one read chunk; `secret_started` = the Helper had begun writing the secret when it
    /// was read.
    pub fn feed(&mut self, bytes: &[u8], secret_started: bool) {
        for &b in bytes {
            if b == b'\n' {
                self.reset();
                continue;
            }
            if self.len == 0 {
                self.before_secret = !secret_started;
            }
            if self.head_len < self.head.len() {
                self.head[self.head_len] = b;
                self.head_len += 1;
            }
            self.last = [self.last[1], b];
            self.len = self.len.saturating_add(1);
        }
    }

    /// Whether the partial line ends in `:` or `: `.
    #[must_use]
    pub fn armed(&self) -> bool {
        self.len > 0 && (self.last[1] == b':' || (self.len >= 2 && self.last == *b": "))
    }

    /// The prompt of the armed partial line, which then ends; `None` when not armed (or nothing
    /// is left of the label after filtering).
    pub fn take(&mut self) -> Option<Prompt> {
        if !self.armed() {
            return None;
        }
        let label = OtpLabel::from_line(&self.head[..self.head_len]);
        let before_secret = self.before_secret;
        self.reset();
        let label = label?;
        Some(Prompt {
            kind: PromptKind::of(&label),
            label,
            before_secret,
        })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn kind(s: &str) -> PromptKind {
        PromptKind::of(&OtpLabel::from_line(s.as_bytes()).unwrap())
    }

    /// T10: the arming rows.
    #[test]
    fn armed_rows() {
        for (input, want) in [
            ("Code:", true),
            ("Code: ", true),
            ("Code", false),
            ("Code:  ", false),
            ("Code:\n", false),
            ("Banner:\n", false),
            ("", false),
            (" ", false),
        ] {
            let mut t = PromptTracker::new();
            t.feed(input.as_bytes(), true);
            assert_eq!(t.armed(), want, "{input:?}");
        }
        let mut t = PromptTracker::new();
        t.feed(b"Code: ", true);
        assert!(t.take().is_some());
        assert!(!t.armed());
        assert!(t.take().is_none());
    }

    /// T11: a prompt split over two reads is one line.
    #[test]
    fn two_reads_one_line() {
        let mut t = PromptTracker::new();
        t.feed(b"Verification ", true);
        assert!(!t.armed());
        t.feed(b"code: ", true);
        let p = t.take().unwrap();
        assert_eq!(p.label.as_str(), "Verification code: ");
        assert_eq!(p.kind, PromptKind::Code);
        assert!(!p.before_secret);
    }

    /// T12 (tracker part): a 10 KiB line ending `: ` is armed; its label is 80 chars.
    #[test]
    fn long_line_still_detected() {
        let mut t = PromptTracker::new();
        t.feed(&vec![b'a'; 10 * 1024], true);
        t.feed(b"code: ", true);
        let p = t.take().unwrap();
        assert_eq!(p.label.as_str(), "a".repeat(80));
    }

    /// T13, T13b: `before_secret` follows the gate at the line's first byte, as read.
    #[test]
    fn before_secret_flag() {
        let mut t = PromptTracker::new();
        t.feed(b"User", false);
        t.feed(b"name: ", true);
        assert!(t.take().unwrap().before_secret);
        // A line begun after the gate (whenever the writer wrote it) is "after": KL13.
        let mut t = PromptTracker::new();
        t.feed(b"x\n", false);
        t.feed(b"Code: ", true);
        assert!(!t.take().unwrap().before_secret);
    }

    /// T90 (+ F4 rows): the kind table.
    #[test]
    fn kind_rows() {
        use PromptKind::*;
        let rows = [
            (
                "Enter 'yes' to accept, 'no' to abort; anything else to view: ",
                CertQuestion,
            ),
            ("Password:", SecretField),
            ("password: ", SecretField),
            ("New password:", SecretField),
            ("Passphrase:", SecretField),
            ("Password or code:", SecretField),
            ("Time-based password or Password:", SecretField),
            ("Second Password:", Code),
            ("One-time password:", Code),
            ("One Time Password:", Code),
            ("OneTimePassword:", Code),
            ("Username:", IdentityField),
            ("GROUP: [a|b]:", IdentityField),
            ("Login:", IdentityField),
            ("Username or code:", IdentityField),
            ("Verification code: ", Code),
            ("Response:", Code),
            ("PIN:", Code),
            ("OTP:", Code),
            ("Token:", Code),
            ("Passcode:", Code),
            ("Enter your 2FA challenge:", Code),
            ("Continue:", Other),
            ("Bestätigungscode:", Other),
            (":", Other),
        ];
        for (label, want) in rows {
            assert_eq!(kind(label), want, "{label}");
        }
    }

    fn not_code_token() -> impl Strategy<Value = String> {
        "[a-z]{1,12}".prop_filter("not a code token", |t| {
            !CODE_TOKENS.contains(&t.as_str())
                && !SECRET_TOKENS.contains(&t.as_str())
                && t != "second"
                && t != "time"
        })
    }

    proptest! {
        /// T91: labels built in the test from non-code tokens are never `Code`; a K1–K3 token
        /// added to a code label makes it not `Code`.
        #[test]
        fn proptest_kind_default_refuses(
            tokens in proptest::collection::vec(not_code_token(), 1..6),
            sep in "[ ,;.\\-/]{1,3}",
            bad in prop::sample::select(vec!["password", "username", "group", "passphrase"]),
        ) {
            let label = format!("{}:", tokens.join(&sep));
            prop_assert_ne!(kind(&label), PromptKind::Code);
            let mixed = format!("{} {bad} code:", tokens.join(&sep));
            prop_assert_ne!(kind(&mixed), PromptKind::Code);
        }
    }

    /// T06 (prompt part): `Debug` hides the label.
    #[test]
    fn prompt_debug_redacted() {
        let mut t = PromptTracker::new();
        t.feed(b"PLANTED-label-018 code:", true);
        let p = t.take().unwrap();
        let text = format!("{p:?} {t:?}");
        assert!(!text.contains("PLANTED"), "{text}");
    }
}
