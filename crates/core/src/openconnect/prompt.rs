//! Prompt detection on openconnect's stderr (task 018).
//!
//! [`PromptTracker`] follows the current stderr line: its length, its first
//! [`LABEL_SOURCE_MAX`]` + 1` bytes, its last two bytes, and whether its first byte was read before
//! the Helper began writing the secret (`before_secret`). A `\n` ends the line and resets it.
//! [`PromptTracker::armed`] is `true` for a partial line (at least one byte, no `\n` yet) whose
//! last byte is `:` or whose last two bytes are `: `; the Helper's stderr drain sends
//! [`PromptTracker::take`] once such a line has stayed unchanged for [`PROMPT_STALL`]. `take`
//! gives a prompt for every armed line: when nothing of its label is left after filtering, the
//! prompt has no label and kind `Other` (refused), so no armed line is dropped unrefused.
//!
//! [`PromptKind::of_line`] sorts a prompt line into a closed, ordered list of kinds (the first
//! match wins); only [`PromptKind::Code`] is answered. It reads the whole line, never the cut
//! label: a line longer than [`LABEL_SOURCE_MAX`] bytes is `Other` (refused) before any rule
//! runs, and a shorter line is classified on all of its [`filter_line`] text. The rules read
//! that text's tokens: the text lowercased (ASCII) and split at every char that is not ASCII
//! alphanumeric.
//!
//! | kind | rule |
//! | --- | --- |
//! | `Other` | the line is longer than [`LABEL_SOURCE_MAX`] bytes |
//! | `CertQuestion` | the label starts with `Enter 'yes' to accept` (openconnect 9.21's C-locale text) |
//! | `SecretField` | a token `password`, `passwd` or `passphrase`, where a `password` token directly after `second` or `time` does not count (each `password` token is checked on its own) |
//! | `IdentityField` | a token `username`, `user`, `login`, `group`, `realm` or `domain` |
//! | `Code` | a token in [`CODE_TOKENS`], or the pair `second password` or `time password` |
//! | `Other` | every other label |

use std::time::Duration;

use secrecy::zeroize::Zeroize;

use crate::ipc::otp::{LABEL_SOURCE_MAX, OtpLabel, filter_line};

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
    /// The kind of the prompt line `line`, read whole (the module docs' table, first match
    /// wins): longer than [`LABEL_SOURCE_MAX`] bytes → `Other`.
    #[must_use]
    pub fn of_line(line: &[u8]) -> Self {
        if line.len() > LABEL_SOURCE_MAX {
            return Self::Other;
        }
        Self::of_text(&filter_line(line))
    }

    /// The table's rules after the length row, on the filtered text of a whole line.
    fn of_text(text: &str) -> Self {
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
    /// The filtered label; `None` when nothing of the line's first [`LABEL_SOURCE_MAX`] bytes is
    /// left after filtering (the kind is then `Other`, and the prompt is refused unshown).
    pub label: Option<OtpLabel>,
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
            // One byte past the label's source, so `of_line` sees an over-long line as one.
            head: vec![0; LABEL_SOURCE_MAX + 1].into_boxed_slice(),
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

    /// The prompt of the armed partial line, which then ends; `None` only when not armed. An
    /// armed line always gives a prompt: with no label left after filtering, its kind is
    /// `Other` (refused), whatever the line names.
    pub fn take(&mut self) -> Option<Prompt> {
        if !self.armed() {
            return None;
        }
        let line = &self.head[..self.head_len];
        let label = OtpLabel::from_line(line);
        let kind = match label {
            Some(_) => PromptKind::of_line(line),
            None => PromptKind::Other,
        };
        let before_secret = self.before_secret;
        self.reset();
        Some(Prompt {
            label,
            kind,
            before_secret,
        })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn kind(s: &str) -> PromptKind {
        PromptKind::of_line(s.as_bytes())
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
        assert_eq!(p.label.as_ref().unwrap().as_str(), "Verification code: ");
        assert_eq!(p.kind, PromptKind::Code);
        assert!(!p.before_secret);
    }

    /// T12 (tracker part): a 10 KiB line ending `: ` is armed; its label is 80 chars and its
    /// kind `Other` (too long to read whole: refused, r2 F1).
    #[test]
    fn long_line_still_detected() {
        let mut t = PromptTracker::new();
        t.feed(&vec![b'a'; 10 * 1024], true);
        t.feed(b"code: ", true);
        let p = t.take().unwrap();
        assert_eq!(p.label.as_ref().unwrap().as_str(), "a".repeat(80));
        assert_eq!(p.kind, PromptKind::Other);
    }

    /// Fed through the tracker in `chunk`-byte reads, as the drain reads it.
    fn tracked(line: &[u8], chunk: usize) -> Prompt {
        let mut t = PromptTracker::new();
        for part in line.chunks(chunk) {
            t.feed(part, true);
        }
        t.take().unwrap()
    }

    /// r1 F1 (reviewer's probe, kept as written): the kind reads the whole line, not the
    /// 80-char label.
    #[test]
    fn kind_reads_the_whole_line() {
        for tail in ["or your Password:", "or your Username:", "Passphrase:"] {
            let line = format!("Enter the verification code {} {tail}", "x".repeat(60));
            let mut t = PromptTracker::new();
            t.feed(line.as_bytes(), true);
            assert_ne!(t.take().unwrap().kind, PromptKind::Code, "{tail}");
        }
    }

    /// r1 F1 class (a guard decides on a cut view of its input): each sibling shape, through
    /// `of_line` and through the tracker fed in 1-, 7- and whole-line reads; the label shown is
    /// still the 80-char cut.
    #[test]
    fn kind_whole_line_siblings() {
        use PromptKind::*;
        let pad = "x".repeat(60);
        let at = |n: usize, tail: &str| {
            let mut l = "a".repeat(n - tail.len());
            l.push_str(tail);
            assert_eq!(l.len(), n);
            l
        };
        let rows: Vec<(String, PromptKind)> = vec![
            // Past char 80: each K1–K3 kind is still found.
            (
                format!("Enter the verification code {pad} or your Password:"),
                SecretField,
            ),
            (
                format!("Enter the verification code {pad} or your Username:"),
                IdentityField,
            ),
            (
                format!("Enter the verification code {pad} Passphrase:"),
                SecretField,
            ),
            (
                format!("Enter the verification code {pad} or GROUP:"),
                IdentityField,
            ),
            (format!("Verification code {pad} second Password:"), Code),
            // Dropped chars before the field name (they never counted toward the 80).
            (
                format!("{}Password or code:", "\u{200B}".repeat(100)),
                SecretField,
            ),
            (
                format!("{}code: Password:", "\x1b[0m".repeat(100)),
                SecretField,
            ),
            ("Password or code:".into(), SecretField),
            (
                format!("{CERT_QUESTION}, 'no' to abort; anything else to view{pad}: "),
                CertQuestion,
            ),
            // The 1024-byte boundary: a line of exactly 1024 bytes is read whole, one byte
            // more is refused whatever it says.
            (at(1024, " code:"), Code),
            (at(1024, " Password code:"), SecretField),
            (at(1025, " code:"), Other),
            (
                format!("Verification code {} Password:", "a".repeat(1100)),
                Other,
            ),
            (
                format!("Verification code {}:", "a".repeat(10 * 1024)),
                Other,
            ),
        ];
        for (line, want) in &rows {
            assert_eq!(PromptKind::of_line(line.as_bytes()), *want, "{line:.40}");
            for chunk in [1, 7, line.len()] {
                let p = tracked(line.as_bytes(), chunk);
                assert_eq!(p.kind, *want, "{line:.40} in {chunk}-byte reads");
                assert!(
                    p.label.as_ref().unwrap().as_str().chars().count()
                        <= crate::ipc::otp::OTP_LABEL_MAX
                );
            }
        }
    }

    /// r2 F1 (reviewer's probe, kept as written): an armed line whose label filters to nothing
    /// is still a prompt, and not a code prompt.
    #[test]
    fn armed_line_with_empty_label_still_refused() {
        for line in [
            [vec![b'\t'; 1100], b"Password:".to_vec()].concat(),
            [vec![0xFF; 1100], b"code:".to_vec()].concat(),
            b"\x1b[1:".to_vec(),
        ] {
            let mut t = PromptTracker::new();
            t.feed(&line, true);
            assert!(t.armed());
            assert_ne!(t.take().unwrap().kind, PromptKind::Code);
        }
    }

    /// r2 F1 class (a guard drops input it can't render instead of refusing it): every shape
    /// whose label filters to nothing, fed in 1-, 7- and whole-line reads, gives exactly one
    /// prompt with no label and kind `Other`, ends the line, and gives no second prompt; the
    /// boundary rows beside them keep a label and their kind.
    #[test]
    fn armed_line_empty_label_siblings() {
        let cat = |parts: &[&[u8]]| parts.concat();
        let empty: Vec<Vec<u8>> = vec![
            cat(&[&[b'\t'; 1100], b"Password:"]),
            cat(&["\u{200B}".repeat(400).as_bytes(), b"Password:"]),
            cat(&[&[0xFF; 1100], b"code:"]),
            cat(&[b"\x1b[", &[b'0'; 1100], b"Password:"]),
            b"\x1b[1:".to_vec(),
            b"\x1b[1: ".to_vec(),
            cat(&[b"\x1b[", &[b'0'; 50], b":"]),
            cat(&[&[b'\t'; 1024], b"Verification code:"]),
            cat(&[&[0xFF; 20], b"\x1b[", &[0xFF; 20], b":"]),
        ];
        for line in &empty {
            let head = &line[..line.len().min(20)];
            assert!(OtpLabel::from_line(line).is_none(), "{head:?}");
            for chunk in [1, 7, line.len()] {
                let mut t = PromptTracker::new();
                for part in line.chunks(chunk) {
                    t.feed(part, true);
                }
                assert!(t.armed(), "{head:?}");
                let p = t.take().expect("an armed line is always a prompt");
                assert_eq!(p.kind, PromptKind::Other, "{head:?} in {chunk}-byte reads");
                assert!(p.label.is_none());
                assert!(!t.armed());
                assert!(t.take().is_none());
            }
        }
        // Beside them: a label survives, so the kind is read as before.
        for (line, want, label) in [
            (
                cat(&[&[b'\t'; 1000], b"Password:"]),
                PromptKind::SecretField,
                "Password:",
            ),
            (cat(&[&[b'\t'; 1019], b"code:"]), PromptKind::Code, "code:"),
            (cat(&[b"\x1b[1m", b"code:"]), PromptKind::Code, "code:"),
        ] {
            let p = tracked(&line, 7);
            assert_eq!(p.kind, want, "{label}");
            assert_eq!(p.label.unwrap().as_str(), label);
        }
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
