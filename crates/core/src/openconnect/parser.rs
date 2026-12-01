//! openconnect's output → typed [`Signal`]s (tasks 007, 008).
//!
//! [`LineReader`] reassembles lines from the chunks a pipe read returns. A line is the bytes
//! before `\n`, at most [`MAX_LINE`] bytes: a longer line is cut, its first [`MAX_LINE`] bytes
//! are handed on at once (as [`LineEnd::Cut`]) and the rest is dropped up to the next `\n`. The
//! buffer is one fixed [`MAX_LINE`]-byte array, allocated once; after each line is handed on, the
//! bytes it held are overwritten with zeros.
//!
//! [`Parser`] matches one line of one [`Stream`] against that stream's closed shape table for its
//! [`OutputMode`] (openconnect 9.21's message strings) with fixed prefixes, exact compares and the
//! typed parsers of `std` ([`IpAddr`]), task 001 ([`Fingerprint`]) and task 008
//! ([`SessionCookie`]); there is no regex. The line is neither trimmed nor otherwise changed.
//!
//! [`OutputMode::Plain`] (a cookie run, `--cookie-on-stdin`; task 007's table):
//!
//! - stdout: `Configured as <ip>…` or `Connected as <ip>…` → [`Signal::Connected`]; the token
//!   after the prefix up to the first `,`, space or line end is an [`IpAddr`], or an IPv6 address
//!   with a `/<prefix>` of 1-3 digits ≤ 128 (the prefix is dropped).
//! - stderr: the hint line [`TRUST_HINT`] (no signal, recognized), then, as the very next stderr
//!   line, four spaces + `--servercert ` + a pin → [`Signal::CertUntrusted`];
//!   `None of the <1-10 digits> fingerprint(s) specified via --servercert match server's
//!   certificate: <pin>` → [`Signal::CertMismatch`]; exactly `Failed to complete
//!   authentication`, `Login failed` or `Login failed.` → [`Signal::AuthFailed`]; exactly
//!   `Cookie was rejected by server; exiting.` → [`Signal::CookieRejected`].
//!
//! [`OutputMode::PrintCookie`] (a password run, `--printcookie`; task 008), where openconnect
//! 9.21 prints the bare cookie on stdout and sends every progress line to stderr:
//!
//! - stdout: only the **first** line, when it ended with `\n` ([`LineEnd::Newline`]) and its bytes
//!   pass [`SessionCookie`]'s rule → [`Signal::SessionCookie`]; every later stdout line yields
//!   nothing (the vpnc-script writes there too).
//! - stderr: the Plain stderr table, plus the Plain stdout `Configured as` / `Connected as` shape.
//!
//! The TLS latch (task 013, Guard 3): a line that starts with [`TLS_PASSED`] (`Connected to HTTPS
//! on `, which openconnect prints once its TLS handshake, and so its certificate check, passed)
//! yields no signal, is not counted, and sets the latch of that [`Parser`] (that stream) for the
//! rest of the run. While it is set, the hint line, the `--servercert` suggestion and the mismatch
//! line yield `None` (counted): after the TLS check, such a line can only be text the server sent
//! (an auth-form banner), never openconnect's own verdict. Every other shape is unchanged. The latch
//! covers the stream that carries the TLS-passed line: stderr in a `--printcookie` run, stdout in a
//! cookie run or a probe (where the cert lines on stderr are not latched; task 013 Known limits 4–6).
//!
//! A pin is the rest of the line, accepted only when [`Fingerprint::try_from`] accepts all of it.
//! Every other line, a table line whose IP, pin or cookie is refused, and a shape read on the
//! other stream or mode yields `None` and adds one to [`Parser::unrecognized_lines`]. Nothing
//! here logs.
//!
//! A stderr [`OutputParser`] also feeds a [`PromptTracker`] (task 018): [`OutputParser::prompt_armed`]
//! reports a partial line ending in `:` / `: `, and [`OutputParser::take_prompt`] turns it into
//! [`Signal::Prompt`] and drops the reader's pending partial line, so the output after the
//! answer starts a new line. A stdout parser has no tracker and is never armed.

use std::fmt;
use std::net::{IpAddr, Ipv6Addr};

use secrecy::zeroize::Zeroize;

use super::AuthInput;
use super::prompt::{Prompt, PromptTracker};
use crate::credentials::SessionCookie;
use crate::profile::Fingerprint;

/// The longest line matched, in bytes (without the `\n`).
pub const MAX_LINE: usize = 4096;

/// The stderr line openconnect prints just before its `--servercert <pin>` suggestion.
pub const TRUST_HINT: &str =
    "To trust this server in future, perhaps add this to your command line:";

/// The prefix of openconnect's line after a passed TLS handshake (`Connected to HTTPS on <host>
/// with ciphersuite …`): the TLS latch (module docs).
pub const TLS_PASSED: &str = "Connected to HTTPS on ";

const SERVERCERT: &str = "    --servercert ";
const MISMATCH_HEAD: &str = "None of the ";
const MISMATCH_TAIL: &str =
    " fingerprint(s) specified via --servercert match server's certificate: ";
const AUTH_FAILED: [&str; 3] = [
    "Failed to complete authentication",
    "Login failed",
    "Login failed.",
];
const COOKIE_REJECTED: &str = "Cookie was rejected by server; exiting.";

/// Which pipe of openconnect a line came from (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stream {
    /// Its stdout.
    Stdout,
    /// Its stderr.
    Stderr,
}

impl Stream {
    /// The log label: `stdout` or `stderr`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
        }
    }
}

/// Which shape table a run's output is matched against (closed list); see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutputMode {
    /// A cookie run: task 007's table.
    Plain,
    /// A password run with `--printcookie`.
    PrintCookie,
}

impl OutputMode {
    /// The mode of a run with `auth`: `Password` → `PrintCookie`, `Cookie` and `None` (the
    /// fingerprint probe) → `Plain`.
    #[must_use]
    pub const fn of(auth: AuthInput) -> Self {
        match auth {
            AuthInput::Password => Self::PrintCookie,
            AuthInput::Cookie | AuthInput::None => Self::Plain,
        }
    }
}

/// How a line handed on by [`LineReader`] ended (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineEnd {
    /// By `\n`.
    Newline,
    /// Cut at [`MAX_LINE`] bytes; the rest of the line was dropped.
    Cut,
    /// By the end of the stream, with no `\n`.
    Eof,
}

/// What a recognized line means (closed list). `Debug` prints the kind and never the IP, pin or
/// cookie.
#[derive(Clone, PartialEq, Eq)]
pub enum Signal {
    /// The Tunnel is configured with this address.
    Connected {
        /// The assigned address.
        ip: IpAddr,
    },
    /// The server certificate failed verification; openconnect suggested this pin.
    CertUntrusted {
        /// The server's pin.
        pin: Fingerprint,
    },
    /// No `--servercert` pin matched the server's certificate, whose pin is this.
    CertMismatch {
        /// The server's pin.
        pin: Fingerprint,
    },
    /// Authentication failed.
    AuthFailed,
    /// The server rejected the Session cookie.
    CookieRejected,
    /// openconnect printed the Session cookie of this login (`--printcookie`).
    SessionCookie(SessionCookie),
    /// A partial stderr line ending in `:` / `: ` stayed unchanged for the stall time (task 018).
    Prompt(Prompt),
}

impl Signal {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Connected { .. } => "Connected",
            Self::CertUntrusted { .. } => "CertUntrusted",
            Self::CertMismatch { .. } => "CertMismatch",
            Self::AuthFailed => "AuthFailed",
            Self::CookieRejected => "CookieRejected",
            Self::SessionCookie(_) => "SessionCookie",
            Self::Prompt(_) => "Prompt",
        }
    }
}

/// The text a redacted field prints.
pub(crate) const REDACTED: &str = "[redacted]";

pub(crate) struct RedactedField;

impl fmt::Debug for RedactedField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl fmt::Debug for Signal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connected { .. } => f
                .debug_struct("Connected")
                .field("ip", &RedactedField)
                .finish(),
            Self::CertUntrusted { .. } | Self::CertMismatch { .. } => f
                .debug_struct(self.kind())
                .field("pin", &RedactedField)
                .finish(),
            Self::AuthFailed | Self::CookieRejected => f.write_str(self.kind()),
            Self::SessionCookie(c) => fmt::Debug::fmt(c, f),
            Self::Prompt(p) => fmt::Debug::fmt(p, f),
        }
    }
}

/// Reassembles lines; see the module docs.
pub struct LineReader {
    buf: Box<[u8]>,
    len: usize,
    discarding: bool,
}

impl fmt::Debug for LineReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LineReader")
            .field("len", &self.len)
            .field("discarding", &self.discarding)
            .finish_non_exhaustive()
    }
}

impl Default for LineReader {
    fn default() -> Self {
        Self::new()
    }
}

impl LineReader {
    /// An empty reader with its [`MAX_LINE`]-byte buffer.
    #[must_use]
    pub fn new() -> Self {
        Self {
            buf: vec![0; MAX_LINE].into_boxed_slice(),
            len: 0,
            discarding: false,
        }
    }

    /// The buffer's capacity (always [`MAX_LINE`]).
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.buf.len()
    }

    /// The whole buffer, for tests that check it was zeroed.
    #[cfg(test)]
    pub(crate) fn raw(&self) -> &[u8] {
        &self.buf
    }

    /// Feeds one read chunk; calls `on_line` for each line it completes or cuts.
    pub fn feed(&mut self, bytes: &[u8], mut on_line: impl FnMut(&[u8], LineEnd)) {
        let mut rest = bytes;
        while !rest.is_empty() {
            if let Some(i) = rest.iter().position(|&b| b == b'\n') {
                self.append(&rest[..i], &mut on_line);
                if self.discarding {
                    self.discarding = false;
                } else {
                    self.hand_on(LineEnd::Newline, &mut on_line);
                }
                rest = &rest[i + 1..];
            } else {
                self.append(rest, &mut on_line);
                rest = &[];
            }
        }
    }

    /// Drops the pending partial line (wiped) and ends any discarding: the next byte starts a
    /// new line.
    pub fn discard_partial(&mut self) {
        self.wipe();
        self.discarding = false;
    }

    /// At EOF: hands on a pending line that had no `\n` (as [`LineEnd::Eof`]).
    pub fn finish(&mut self, mut on_line: impl FnMut(&[u8], LineEnd)) {
        if !self.discarding && self.len > 0 {
            self.hand_on(LineEnd::Eof, &mut on_line);
        }
        self.wipe();
        self.discarding = false;
    }

    fn hand_on(&mut self, end: LineEnd, on_line: &mut impl FnMut(&[u8], LineEnd)) {
        on_line(&self.buf[..self.len], end);
        self.wipe();
    }

    fn wipe(&mut self) {
        self.buf[..self.len].zeroize();
        self.len = 0;
    }

    fn append(&mut self, seg: &[u8], on_line: &mut impl FnMut(&[u8], LineEnd)) {
        if self.discarding {
            return;
        }
        let room = MAX_LINE - self.len;
        if seg.len() <= room {
            self.buf[self.len..self.len + seg.len()].copy_from_slice(seg);
            self.len += seg.len();
        } else {
            self.buf[self.len..].copy_from_slice(&seg[..room]);
            self.len = MAX_LINE;
            self.hand_on(LineEnd::Cut, on_line);
            self.discarding = true;
        }
    }
}

/// Matches lines of one stream; see the module docs.
#[derive(Debug)]
pub struct Parser {
    stream: Stream,
    mode: OutputMode,
    hint: bool,
    tls_passed: bool,
    lines_seen: u64,
    unrecognized_lines: u64,
}

impl Parser {
    /// A parser for `stream`'s [`OutputMode::Plain`] table.
    #[must_use]
    pub const fn new(stream: Stream) -> Self {
        Self::with_mode(stream, OutputMode::Plain)
    }

    /// A parser for `stream`'s table in `mode`.
    #[must_use]
    pub const fn with_mode(stream: Stream, mode: OutputMode) -> Self {
        Self {
            stream,
            mode,
            hint: false,
            tls_passed: false,
            lines_seen: 0,
            unrecognized_lines: 0,
        }
    }

    /// The lines that yielded no signal and were not the hint line (saturating).
    #[must_use]
    pub const fn unrecognized_lines(&self) -> u64 {
        self.unrecognized_lines
    }

    /// Matches one line (without its `\n`) that ended with `\n`.
    pub fn line(&mut self, line: &[u8]) -> Option<Signal> {
        self.line_ended(line, LineEnd::Newline)
    }

    /// Matches one line that ended as `end`.
    pub fn line_ended(&mut self, line: &[u8], end: LineEnd) -> Option<Signal> {
        let first = self.lines_seen == 0;
        self.lines_seen = self.lines_seen.saturating_add(1);
        let hint_before = std::mem::replace(&mut self.hint, false);
        if line.starts_with(TLS_PASSED.as_bytes()) {
            self.tls_passed = true;
            return None;
        }
        let tls_passed = self.tls_passed;
        let signal = match (self.stream, self.mode) {
            (Stream::Stdout, OutputMode::PrintCookie) => {
                if first && end == LineEnd::Newline {
                    SessionCookie::from_bytes(line)
                        .ok()
                        .map(Signal::SessionCookie)
                } else {
                    None
                }
            }
            (Stream::Stdout, OutputMode::Plain) => {
                connected(&String::from_utf8_lossy(line)).map(|ip| Signal::Connected { ip })
            }
            (Stream::Stderr, mode) => {
                let text = String::from_utf8_lossy(line);
                if text == TRUST_HINT && !tls_passed {
                    self.hint = true;
                    return None;
                }
                stderr_shape(&text, hint_before, tls_passed).or_else(|| match mode {
                    OutputMode::PrintCookie => connected(&text).map(|ip| Signal::Connected { ip }),
                    OutputMode::Plain => None,
                })
            }
        };
        if signal.is_none() {
            self.unrecognized_lines = self.unrecognized_lines.saturating_add(1);
        }
        signal
    }
}

fn connected(text: &str) -> Option<IpAddr> {
    let rest = text
        .strip_prefix("Configured as ")
        .or_else(|| text.strip_prefix("Connected as "))?;
    let end = rest.find([',', ' ']).unwrap_or(rest.len());
    parse_ip(&rest[..end])
}

fn parse_ip(token: &str) -> Option<IpAddr> {
    match token.split_once('/') {
        Some((addr, prefix)) => {
            if prefix.is_empty() || prefix.len() > 3 || !prefix.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let bits: u8 = prefix.parse().ok()?;
            if bits > 128 {
                return None;
            }
            addr.parse::<Ipv6Addr>().ok().map(IpAddr::V6)
        }
        None => token.parse().ok(),
    }
}

fn stderr_shape(text: &str, hint_before: bool, tls_passed: bool) -> Option<Signal> {
    if tls_passed && (text == TRUST_HINT || text.starts_with(MISMATCH_HEAD)) {
        return None;
    }
    if hint_before && let Some(pin) = text.strip_prefix(SERVERCERT) {
        return Fingerprint::try_from(pin)
            .ok()
            .map(|pin| Signal::CertUntrusted { pin });
    }
    if let Some(rest) = text.strip_prefix(MISMATCH_HEAD) {
        let digits = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if digits == 0 || digits > 10 {
            return None;
        }
        let pin = rest[digits..].strip_prefix(MISMATCH_TAIL)?;
        return Fingerprint::try_from(pin)
            .ok()
            .map(|pin| Signal::CertMismatch { pin });
    }
    if AUTH_FAILED.contains(&text) {
        return Some(Signal::AuthFailed);
    }
    if text == COOKIE_REJECTED {
        return Some(Signal::CookieRejected);
    }
    None
}

/// A [`LineReader`] and a [`Parser`] for one stream.
#[derive(Debug)]
pub struct OutputParser {
    reader: LineReader,
    parser: Parser,
    prompts: Option<PromptTracker>,
}

impl OutputParser {
    /// A parser for `stream` in [`OutputMode::Plain`].
    #[must_use]
    pub fn new(stream: Stream) -> Self {
        Self::with_mode(stream, OutputMode::Plain)
    }

    /// A parser for `stream` in `mode`.
    #[must_use]
    pub fn with_mode(stream: Stream, mode: OutputMode) -> Self {
        Self {
            reader: LineReader::new(),
            parser: Parser::with_mode(stream, mode),
            prompts: (stream == Stream::Stderr).then(PromptTracker::new),
        }
    }

    /// Feeds one read chunk; returns the signals of the lines it completed, in order. The
    /// prompt tracker counts the chunk as read after the secret write began.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Signal> {
        self.feed_gated(bytes, true)
    }

    /// As [`OutputParser::feed`]; `secret_started` = the Helper had begun writing the secret
    /// when the chunk was read (task 018).
    pub fn feed_gated(&mut self, bytes: &[u8], secret_started: bool) -> Vec<Signal> {
        if let Some(t) = &mut self.prompts {
            t.feed(bytes, secret_started);
        }
        let mut out = Vec::new();
        let parser = &mut self.parser;
        self.reader
            .feed(bytes, |line, end| out.extend(parser.line_ended(line, end)));
        out
    }

    /// At EOF: the signal of a last line without `\n`, if any.
    pub fn finish(&mut self) -> Option<Signal> {
        let mut out = None;
        let parser = &mut self.parser;
        self.reader
            .finish(|line, end| out = parser.line_ended(line, end));
        out
    }

    /// Whether a stderr partial line ends in `:` / `: ` (always `false` on stdout).
    #[must_use]
    pub fn prompt_armed(&self) -> bool {
        self.prompts.as_ref().is_some_and(PromptTracker::armed)
    }

    /// The armed partial line as [`Signal::Prompt`], which ends that line; `None` when not armed.
    pub fn take_prompt(&mut self) -> Option<Signal> {
        let prompt = self.prompts.as_mut()?.take()?;
        self.reader.discard_partial();
        Some(Signal::Prompt(prompt))
    }

    /// See [`Parser::unrecognized_lines`].
    #[must_use]
    pub const fn unrecognized_lines(&self) -> u64 {
        self.parser.unrecognized_lines()
    }

    /// See [`LineReader::capacity`].
    #[must_use]
    pub fn buffer_capacity(&self) -> usize {
        self.reader.capacity()
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    type Row = (&'static str, Vec<String>, Vec<Option<Signal>>, u64);

    /// A canonical pin (base64 of SHA-256 of the empty input).
    const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
    const PIN2: &str = "pin-sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

    fn pin(s: &str) -> Fingerprint {
        Fingerprint::try_from(s).unwrap()
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn one(stream: Stream, line: &str) -> (Option<Signal>, u64) {
        let mut p = Parser::new(stream);
        let s = p.line(line.as_bytes());
        (s, p.unrecognized_lines())
    }

    fn mismatch(n: &str, pin: &str) -> String {
        format!(
            "None of the {n} fingerprint(s) specified via --servercert match server's certificate: {pin}"
        )
    }

    /// T02.
    #[test]
    fn connected_ip_shapes() {
        let ok = [
            (
                "Configured as 10.0.0.5, with SSL connected and DTLS in progress",
                "10.0.0.5",
            ),
            (
                "Configured as 10.0.0.5 + 2001:db8::5/64, with SSL connected and DTLS in progress",
                "10.0.0.5",
            ),
            (
                "Configured as 2001:db8::5/64, with SSL connected and DTLS in progress",
                "2001:db8::5",
            ),
            ("Configured as 2001:db8::5/0, with SSL", "2001:db8::5"),
            ("Configured as 2001:db8::5/128, with SSL", "2001:db8::5"),
            ("Configured as 2001:db8::5, with SSL", "2001:db8::5"),
            ("Connected as 192.168.1.10, using SSL", "192.168.1.10"),
            ("Configured as 1.2.3.4", "1.2.3.4"),
        ];
        for (line, want) in ok {
            assert_eq!(
                one(Stream::Stdout, line),
                (Some(Signal::Connected { ip: ip(want) }), 0),
                "{line}"
            );
            assert_eq!(one(Stream::Stderr, line), (None, 1), "wrong stream: {line}");
        }
        let refused = [
            "Configured as 999.1.1.1, with SSL",
            "Configured as fe80::1%en0, with SSL",
            "Configured as 1.2.3.4/24, with SSL",
            "Configured as 01.2.3.4, with SSL",
            "Configured as 2001:db8::5/129, with SSL",
            "Configured as 2001:db8::5/, with SSL",
            "Configured as 2001:db8::5/0128, with SSL",
            "Configured as 2001:db8::5/x, with SSL",
            "Configured as , with SSL",
            "Configured as ",
            "Configured as 1.2.3.4\0, with SSL",
            "Configured as 1.2.3.4\x1b[0m, with SSL",
            "\x1b[32mConfigured as 1.2.3.4",
            "configured as 1.2.3.4",
            " Configured as 1.2.3.4",
            "Configured  as 1.2.3.4",
        ];
        for line in refused {
            assert_eq!(one(Stream::Stdout, line), (None, 1), "{line:?}");
        }
        // The TLS-passed line is no `Connected` either; it sets the task 013 latch (not counted).
        assert_eq!(
            one(
                Stream::Stdout,
                "Connected to HTTPS on vpn.example.com with ciphersuite TLS1.3"
            ),
            (None, 0)
        );
    }

    /// T03.
    #[test]
    fn pin_shapes() {
        let feed = |stream: Stream, lines: &[String]| {
            let mut p = Parser::new(stream);
            let out: Vec<Option<Signal>> = lines.iter().map(|l| p.line(l.as_bytes())).collect();
            (out, p.unrecognized_lines())
        };
        let hint = TRUST_HINT.to_owned();
        let sc = |p: &str| format!("    --servercert {p}");
        assert_eq!(
            feed(Stream::Stderr, &[hint.clone(), sc(PIN)]),
            (vec![None, Some(Signal::CertUntrusted { pin: pin(PIN) })], 0)
        );
        for n in ["1", "12", "1234567890"] {
            assert_eq!(
                one(Stream::Stderr, &mismatch(n, PIN2)),
                (Some(Signal::CertMismatch { pin: pin(PIN2) }), 0),
                "{n}"
            );
        }
        let body = &PIN["pin-sha256:".len()..];
        let bad_pins = [
            format!("pin-sha256:{}=", &body[..42]),
            format!("pin-sha256:{}A=", &body[..43]),
            "pin-sha256:$(touch /tmp/x)".to_owned(),
            format!("pin-sha256:{}V=", &body[..42]),
            format!("pin-sha256:{}", &body[..43]),
            format!("{PIN} x"),
            format!("{PIN}\r"),
            String::new(),
        ];
        for bad in &bad_pins {
            assert_eq!(
                feed(Stream::Stderr, &[hint.clone(), sc(bad)]),
                (vec![None, None], 1),
                "{bad}"
            );
            assert_eq!(one(Stream::Stderr, &mismatch("1", bad)), (None, 1), "{bad}");
        }
        let rows: Vec<Row> = vec![
            ("servercert without hint", vec![sc(PIN)], vec![None], 1),
            (
                "hint, other line, servercert",
                vec![hint.clone(), "Enter x".into(), sc(PIN)],
                vec![None, None, None],
                2,
            ),
            (
                "hint, servercert twice",
                vec![hint.clone(), sc(PIN), sc(PIN)],
                vec![None, Some(Signal::CertUntrusted { pin: pin(PIN) }), None],
                1,
            ),
            (
                "3 spaces",
                vec![hint.clone(), format!("   --servercert {PIN}")],
                vec![None, None],
                1,
            ),
            (
                "5 spaces",
                vec![hint.clone(), format!("     --servercert {PIN}")],
                vec![None, None],
                1,
            ),
            ("count empty", vec![mismatch("", PIN)], vec![None], 1),
            ("count -1", vec![mismatch("-1", PIN)], vec![None], 1),
            (
                "count 11 digits",
                vec![mismatch("12345678901", PIN)],
                vec![None],
                1,
            ),
            ("count x", vec![mismatch("x", PIN)], vec![None], 1),
        ];
        for (name, lines, want, unrec) in rows {
            assert_eq!(feed(Stream::Stderr, &lines), (want, unrec), "{name}");
        }
        // A pin split by `\n`: two lines, neither yields.
        let mut op = OutputParser::new(Stream::Stderr);
        let split = format!(
            "{TRUST_HINT}\n    --servercert {}\n{}\n",
            &PIN[..30],
            &PIN[30..]
        );
        assert_eq!(op.feed(split.as_bytes()), vec![]);
        assert_eq!(op.unrecognized_lines(), 2);
        // Wrong stream: the pair and the mismatch line on stdout.
        assert_eq!(
            feed(Stream::Stdout, &[hint.clone(), sc(PIN), mismatch("1", PIN)]),
            (vec![None, None, None], 3)
        );
    }

    /// T04 (Guards rule 5: the last row is a construct defined here).
    #[test]
    fn exact_lines_and_near_misses() {
        for line in AUTH_FAILED {
            assert_eq!(one(Stream::Stderr, line), (Some(Signal::AuthFailed), 0));
            assert_eq!(one(Stream::Stdout, line), (None, 1), "wrong stream");
        }
        assert_eq!(
            one(Stream::Stderr, COOKIE_REJECTED),
            (Some(Signal::CookieRejected), 0)
        );
        assert_eq!(one(Stream::Stdout, COOKIE_REJECTED), (None, 1));
        let mut p = Parser::new(Stream::Stdout);
        assert_eq!(p.line(TRUST_HINT.as_bytes()), None);
        assert_eq!(p.line(format!("    --servercert {PIN}").as_bytes()), None);
        assert_eq!(p.unrecognized_lines(), 2, "a hint on stdout sets nothing");
        for line in [
            "Login failed for x",
            "Login failed..",
            "login failed",
            " Login failed",
            "Login failed\r",
            "Cookie was rejected by server; exiting",
            "Failed to complete authentication\0",
            "Failed to complete authentication.",
            "",
            "TestOnly-Configured as 1.2.3.4",
        ] {
            assert_eq!(one(Stream::Stderr, line), (None, 1), "{line:?}");
            assert_eq!(one(Stream::Stdout, line), (None, 1), "{line:?}");
        }
    }

    fn lines_of(chunks: &[&[u8]]) -> Vec<Vec<u8>> {
        let mut r = LineReader::new();
        let mut out = Vec::new();
        for c in chunks {
            r.feed(c, |l, _| out.push(l.to_vec()));
        }
        r.finish(|l, _| out.push(l.to_vec()));
        out
    }

    /// T06.
    #[test]
    fn line_cap_boundaries() {
        let exact = vec![b'a'; MAX_LINE];
        let mut input = exact.clone();
        input.push(b'\n');
        assert_eq!(lines_of(&[&input]), vec![exact.clone()]);
        let mut over = vec![b'b'; MAX_LINE + 1];
        over.push(b'\n');
        over.extend_from_slice(b"next\n");
        assert_eq!(
            lines_of(&[&over]),
            vec![vec![b'b'; MAX_LINE], b"next".to_vec()]
        );
        // Split exactly at the cap.
        assert_eq!(
            lines_of(&[&exact, b"\n"]),
            vec![exact.clone()],
            "4096 then newline"
        );
        assert_eq!(
            lines_of(&[&exact, b"x\nok\n"]),
            vec![exact.clone(), b"ok".to_vec()],
            "4097 across chunks"
        );
        let mut op = OutputParser::new(Stream::Stderr);
        let mib = vec![b'x'; 1024 * 1024];
        let mut signals = Vec::new();
        for chunk in mib.chunks(8192) {
            signals.extend(op.feed(chunk));
        }
        assert_eq!(op.buffer_capacity(), MAX_LINE);
        signals.extend(op.feed(b"\nLogin failed\n"));
        assert_eq!(signals, vec![Signal::AuthFailed]);
        assert_eq!(op.unrecognized_lines(), 1, "the cut prefix only");
        assert_eq!(op.buffer_capacity(), MAX_LINE);
        // A pin line cut by the cap yields nothing.
        let mut op = OutputParser::new(Stream::Stderr);
        let padded = format!(
            "{TRUST_HINT}\n    --servercert {}{PIN}\n",
            " ".repeat(MAX_LINE)
        );
        assert_eq!(op.feed(padded.as_bytes()), vec![]);
        // No trailing newline: `finish` hands the line on.
        let mut op = OutputParser::new(Stream::Stdout);
        assert_eq!(op.feed(b"Configured as 10.0.0.1"), vec![]);
        assert_eq!(op.finish(), Some(Signal::Connected { ip: ip("10.0.0.1") }));
        assert_eq!(op.finish(), None);
    }

    /// T07.
    #[test]
    fn many_short_lines_grow_only_counters() {
        let mut op = OutputParser::new(Stream::Stdout);
        let block = b"x\n".repeat(1000);
        for _ in 0..100 {
            assert_eq!(op.feed(&block), vec![]);
        }
        assert_eq!(op.unrecognized_lines(), 100_000);
        assert_eq!(op.buffer_capacity(), MAX_LINE);
    }

    /// T08.
    #[test]
    fn control_and_invalid_bytes() {
        let rows: [&[u8]; 6] = [
            b"Configured as 1.2.3.4\xff, with SSL",
            b"\xffConfigured as 1.2.3.4",
            b"Login failed\xff",
            b"Login\0failed",
            b"\x1b[31mLogin failed\x1b[0m",
            b"Cookie was rejected by server; exiting.\x00",
        ];
        for row in rows {
            for stream in [Stream::Stdout, Stream::Stderr] {
                let mut p = Parser::new(stream);
                assert_eq!(p.line(row), None, "{row:?}");
                assert_eq!(p.unrecognized_lines(), 1);
            }
        }
    }

    /// T09.
    #[test]
    fn signal_debug_redacts() {
        let signals = [
            Signal::Connected {
                ip: ip("10.66.77.88"),
            },
            Signal::Connected {
                ip: ip("2001:db8::77"),
            },
            Signal::CertUntrusted { pin: pin(PIN) },
            Signal::CertMismatch { pin: pin(PIN) },
        ];
        for s in signals {
            for text in [format!("{s:?}"), format!("{s:#?}")] {
                for planted in ["10.66.77.88", "2001:db8::77", PIN, &PIN[11..30]] {
                    assert!(!text.contains(planted), "{text}");
                }
                assert!(text.contains(REDACTED), "{text}");
                assert!(text.contains(s.kind()), "{text}");
            }
        }
        assert_eq!(format!("{:?}", Signal::AuthFailed), "AuthFailed");
        assert_eq!(format!("{:?}", Signal::CookieRejected), "CookieRejected");
    }

    fn cookie(v: &[u8]) -> Signal {
        Signal::SessionCookie(SessionCookie::from_bytes(v).unwrap())
    }

    /// Feeds `bytes` to a `PrintCookie` stdout parser; returns the signals (feed + finish) and the
    /// unrecognized count.
    fn print_cookie_stdout(bytes: &[u8]) -> (Vec<Signal>, u64) {
        let mut op = OutputParser::with_mode(Stream::Stdout, OutputMode::PrintCookie);
        let mut out = op.feed(bytes);
        out.extend(op.finish());
        (out, op.unrecognized_lines())
    }

    /// T03 (Guards rule 5: `TestOnly-\x7f` is a construct defined here).
    #[test]
    fn cookie_line_shapes() {
        let mut all = Vec::new();
        for b in 0x20..=0x7Eu8 {
            if b != b'\'' && b != b'"' {
                all.push(b);
            }
        }
        let mut all_inner = vec![b'a'];
        all_inner.extend(&all);
        all_inner.push(b'z');
        let accepted: Vec<Vec<u8>> = vec![
            b"v".to_vec(),
            vec![b'a'; 4096],
            all_inner,
            b"MRHSession=a; F5_ST=b".to_vec(),
            b"DSID=a; DSFirst=b; DSLast=c".to_vec(),
            b"v trailing".to_vec(),
        ];
        for v in accepted {
            let mut line = v.clone();
            line.push(b'\n');
            assert_eq!(
                print_cookie_stdout(&line),
                (vec![cookie(&v)], 0),
                "{}",
                String::from_utf8_lossy(&v)
            );
        }
        let refused: [&[u8]; 14] = [
            b"",
            b" v",
            b"v ",
            b"a'b",
            b"\"v\"",
            b"COOKIE='v'",
            b"xCOOKIE='v'",
            b"v\r",
            b"v\0",
            "vé".as_bytes(),
            b"\x1b[0mv",
            b"v\x7f",
            b"v\xff",
            b"TestOnly-\x7f",
        ];
        for v in refused {
            let mut line = v.to_vec();
            line.push(b'\n');
            assert_eq!(print_cookie_stdout(&line), (vec![], 1), "{v:?}");
        }
    }

    /// T04: the 4096-byte boundary, the cut, EOF without `\n`, and every chunk split.
    #[test]
    fn cookie_boundaries_and_line_end() {
        let mut max = vec![b'c'; 4096];
        max.push(b'\n');
        assert_eq!(print_cookie_stdout(&max), (vec![cookie(&[b'c'; 4096])], 0));
        let mut over = vec![b'c'; 4097];
        over.push(b'\n');
        assert_eq!(print_cookie_stdout(&over), (vec![], 1));
        let mut ends = Vec::new();
        let mut r = LineReader::new();
        r.feed(&over, |_, e| ends.push(e));
        assert_eq!(ends, vec![LineEnd::Cut]);
        assert_eq!(print_cookie_stdout(b"valid-at-eof"), (vec![], 1));
        let mut r = LineReader::new();
        let mut ends = Vec::new();
        r.feed(b"a\nb", |_, e| ends.push(e));
        r.finish(|_, e| ends.push(e));
        assert_eq!(ends, vec![LineEnd::Newline, LineEnd::Eof]);
        let line = b"webvpn=0123456789abcdef0123456789abcdef; x=0123456789abcdef01\n";
        for cut in 0..=line.len() {
            let mut op = OutputParser::with_mode(Stream::Stdout, OutputMode::PrintCookie);
            let mut out = op.feed(&line[..cut]);
            out.extend(op.feed(&line[cut..]));
            out.extend(op.finish());
            assert_eq!(out, vec![cookie(&line[..line.len() - 1])], "cut {cut}");
        }
    }

    /// T05: only stdout line 1 of a `PrintCookie` run.
    #[test]
    fn only_first_stdout_line_in_printcookie_mode() {
        assert_eq!(print_cookie_stdout(b"a b \nvalid\n"), (vec![], 2));
        assert_eq!(
            print_cookie_stdout(b"first\nsecond\nadd net 10.0.0.0: gateway 10.0.0.1\n"),
            (vec![cookie(b"first")], 2)
        );
        let mut err = Parser::with_mode(Stream::Stderr, OutputMode::PrintCookie);
        assert_eq!(err.line(b"valid"), None);
        assert_eq!(err.unrecognized_lines(), 1);
        let mut plain = Parser::new(Stream::Stdout);
        assert_eq!(plain.line(b"valid"), None);
        assert_eq!(plain.unrecognized_lines(), 1);
        assert_eq!(
            OutputMode::of(super::super::AuthInput::Password),
            OutputMode::PrintCookie
        );
        assert_eq!(
            OutputMode::of(super::super::AuthInput::Cookie),
            OutputMode::Plain
        );
    }

    /// T06: with `--printcookie` openconnect writes progress to stderr.
    #[test]
    fn connected_on_stderr_in_printcookie_mode() {
        let line = "Configured as 10.0.0.5, with SSL connected and DTLS in progress";
        let mut pc = Parser::with_mode(Stream::Stderr, OutputMode::PrintCookie);
        assert_eq!(
            pc.line(line.as_bytes()),
            Some(Signal::Connected { ip: ip("10.0.0.5") })
        );
        assert_eq!(
            pc.line(b"Connected as 192.168.1.10, using SSL"),
            Some(Signal::Connected {
                ip: ip("192.168.1.10")
            })
        );
        assert_eq!(pc.line(b"Login failed"), Some(Signal::AuthFailed));
        assert_eq!(pc.line(b"Configured as 999.1.1.1, with SSL"), None);
        assert_eq!(pc.unrecognized_lines(), 1);
        assert_eq!(
            one(Stream::Stderr, line),
            (None, 1),
            "Plain keeps 007's table"
        );
        let mut out = Parser::with_mode(Stream::Stdout, OutputMode::PrintCookie);
        assert_eq!(out.line(b"x"), Some(cookie(b"x")));
        assert_eq!(out.line(line.as_bytes()), None, "stdout line 2");
    }

    /// T07: the bytes of a handed-on line are zeroed; the capacity stays `MAX_LINE`.
    #[test]
    fn buffer_zeroized_after_line() {
        let mut r = LineReader::new();
        r.feed(b"PLANTED-cookie-1\npartial-PLANTED", |_, _| {});
        assert!(r.raw()[..20].starts_with(b"partial-PLANTED"));
        r.finish(|_, _| {});
        assert!(r.raw().iter().all(|&b| b == 0));
        let mut long = vec![b'k'; 5000];
        long.push(b'\n');
        r.feed(&long, |_, _| {});
        assert!(r.raw().iter().all(|&b| b == 0));
        assert_eq!(r.capacity(), MAX_LINE);
    }

    /// Review r1 finding 2: a reader or parser holding a partial cookie line prints none of it.
    #[test]
    fn reader_and_parser_debug_hide_buffered_bytes() {
        let mut r = LineReader::new();
        r.feed(b"PLANTED-partial", |_, _| {});
        let mut op = OutputParser::with_mode(Stream::Stdout, OutputMode::PrintCookie);
        assert_eq!(op.feed(b"PLANTED-partial"), vec![]);
        for text in [
            format!("{r:?}"),
            format!("{r:#?}"),
            format!("{op:?}"),
            format!("{op:#?}"),
        ] {
            assert!(!text.contains("PLANTED"), "{text}");
            assert!(!text.contains("80, 76"), "byte list: {text}");
        }
    }

    /// T08: the cookie signal's `Debug` hides the value.
    #[test]
    fn cookie_signal_debug_redacts() {
        let s = cookie(b"PLANTED-cookie-77");
        assert_eq!(format!("{s:?}"), "SessionCookie([REDACTED])");
        assert_eq!(format!("{s:#?}"), "SessionCookie([REDACTED])");
        assert_eq!(s.kind(), "SessionCookie");
    }

    /// Task 013 T04 (Guard 3): after the TLS-passed line, a stream yields no cert signal; before
    /// it, the real mismatch line still does. The spoofed pin is defined here.
    #[test]
    #[allow(clippy::too_many_lines, reason = "one row per shape")]
    fn tls_latch_table() {
        const SPOOF: &str = "pin-sha256:c3Bvb2ZlZC1ieS10aGUtYmFubmVyLWxpbmUtdDA0LXg=";
        let spoof = pin(SPOOF);
        let tls = "Connected to HTTPS on vpn.example.com with ciphersuite (TLS1.3)-(AES-256-GCM)";
        let run = |mode: OutputMode, stream: Stream, lines: &[String]| {
            let mut p = Parser::with_mode(stream, mode);
            let got: Vec<Option<Signal>> = lines.iter().map(|l| p.line(l.as_bytes())).collect();
            (got, p.unrecognized_lines())
        };
        let s = |t: &str| t.to_owned();
        for mode in [OutputMode::Plain, OutputMode::PrintCookie] {
            // The spoof after the TLS line: ignored and counted.
            assert_eq!(
                run(mode, Stream::Stderr, &[s(tls), mismatch("1", SPOOF)]),
                (vec![None, None], 1),
                "{mode:?} spoof after TLS"
            );
            // The real mismatch (no TLS line before it) still yields.
            assert_eq!(
                run(mode, Stream::Stderr, &[mismatch("1", SPOOF)]),
                (vec![Some(Signal::CertMismatch { pin: spoof.clone() })], 0),
                "{mode:?} real mismatch"
            );
            assert_eq!(
                run(mode, Stream::Stderr, &[mismatch("1", SPOOF), s(tls)]),
                (
                    vec![Some(Signal::CertMismatch { pin: spoof.clone() }), None],
                    0
                ),
                "{mode:?} mismatch then TLS"
            );
            // Hint + suggestion after the TLS line: no CertUntrusted.
            assert_eq!(
                run(
                    mode,
                    Stream::Stderr,
                    &[s(tls), s(TRUST_HINT), format!("    --servercert {SPOOF}")]
                ),
                (vec![None, None, None], 2),
                "{mode:?} untrusted after TLS"
            );
            // A hint before the TLS line does not carry over it.
            assert_eq!(
                run(
                    mode,
                    Stream::Stderr,
                    &[s(TRUST_HINT), s(tls), format!("    --servercert {SPOOF}")]
                ),
                (vec![None, None, None], 1),
                "{mode:?} hint, TLS, suggestion"
            );
            // Other shapes are unchanged after the latch.
            assert_eq!(
                run(mode, Stream::Stderr, &[s(tls), s("Login failed")]),
                (vec![None, Some(Signal::AuthFailed)], 0),
                "{mode:?} auth failed after TLS"
            );
            // Near-misses of the prefix don't latch.
            for near in [
                "Connected to HTTP on vpn.example.com",
                " Connected to HTTPS on vpn.example.com",
                "connected to HTTPS on vpn.example.com",
                "Connected to HTTPS",
            ] {
                assert_eq!(
                    run(mode, Stream::Stderr, &[s(near), mismatch("1", SPOOF)]),
                    (
                        vec![None, Some(Signal::CertMismatch { pin: spoof.clone() })],
                        1
                    ),
                    "{mode:?} near miss {near:?}"
                );
            }
        }
        // PrintCookie: the TLS line on stderr also leaves `Connected` working.
        assert_eq!(
            run(
                OutputMode::PrintCookie,
                Stream::Stderr,
                &[s(tls), s("Configured as 10.0.0.5, with SSL")]
            ),
            (
                vec![None, Some(Signal::Connected { ip: ip("10.0.0.5") })],
                0
            )
        );
        // The latch is per parser: the TLS line on stdout doesn't latch the stderr parser.
        let mut out = Parser::new(Stream::Stdout);
        let mut err = Parser::new(Stream::Stderr);
        assert_eq!(out.line(tls.as_bytes()), None);
        assert_eq!(out.unrecognized_lines(), 0);
        assert_eq!(
            err.line(mismatch("1", SPOOF).as_bytes()),
            Some(Signal::CertMismatch { pin: spoof })
        );
        assert_eq!(TLS_PASSED, "Connected to HTTPS on ");
    }

    fn stream_bytes() -> impl Strategy<Value = Vec<u8>> {
        let line = prop_oneof![
            Just(b"Configured as 10.0.0.5, with SSL".to_vec()),
            Just(b"Login failed".to_vec()),
            Just(TRUST_HINT.as_bytes().to_vec()),
            Just(format!("    --servercert {PIN}").into_bytes()),
            proptest::collection::vec(
                any::<u8>().prop_filter("no newline", |b| *b != b'\n'),
                0..300
            ),
        ];
        proptest::collection::vec(line, 0..40).prop_map(|lines| {
            let mut out = Vec::new();
            for l in lines {
                out.extend(l);
                out.push(b'\n');
            }
            out
        })
    }

    fn run(stream: Stream, bytes: &[u8], cuts: &[usize]) -> (Vec<Signal>, Option<Signal>, u64) {
        let mut op = OutputParser::new(stream);
        let mut signals = Vec::new();
        let mut last = 0;
        let mut points: Vec<usize> = cuts.iter().map(|c| c % (bytes.len() + 1)).collect();
        points.sort_unstable();
        for p in points {
            signals.extend(op.feed(&bytes[last..p]));
            last = p;
        }
        signals.extend(op.feed(&bytes[last..]));
        let end = op.finish();
        (signals, end, op.unrecognized_lines())
    }

    proptest! {
        /// T05: any split of the input gives the same signals and counts as one read.
        #[test]
        fn proptest_chunking_keeps_lines(
            bytes in stream_bytes(),
            cuts in proptest::collection::vec(any::<usize>(), 0..20),
        ) {
            for stream in [Stream::Stdout, Stream::Stderr] {
                prop_assert_eq!(run(stream, &bytes, &cuts), run(stream, &bytes, &[]));
            }
        }

        /// T08: arbitrary bytes never panic; every line is a signal, the hint or counted.
        #[test]
        fn proptest_any_bytes(bytes in proptest::collection::vec(any::<u8>(), 0..10_000)) {
            for stream in [Stream::Stdout, Stream::Stderr] {
                let mut r = LineReader::new();
                let mut p = Parser::new(stream);
                let (mut lines, mut signals, mut hints) = (0u64, 0u64, 0u64);
                let mut on_line = |l: &[u8], _: LineEnd| {
                    lines += 1;
                    if p.line(l).is_some() {
                        signals += 1;
                    } else if stream == Stream::Stderr && l == TRUST_HINT.as_bytes() {
                        hints += 1;
                    }
                };
                r.feed(&bytes, &mut on_line);
                r.finish(&mut on_line);
                prop_assert_eq!(signals + hints + p.unrecognized_lines(), lines);
                prop_assert_eq!(r.capacity(), MAX_LINE);
            }
        }
    }

    /// T10 (stdout part), T12: a stdout parser is never armed; after a long stderr prompt is
    /// taken, the next output starts a new line.
    #[test]
    fn prompt_take_ends_the_partial_line() {
        let mut out = OutputParser::with_mode(Stream::Stdout, OutputMode::PrintCookie);
        out.feed(b"Code: ");
        assert!(!out.prompt_armed());
        assert!(out.take_prompt().is_none());

        let mut err = OutputParser::with_mode(Stream::Stderr, OutputMode::PrintCookie);
        let mut long = vec![b'a'; 10 * 1024];
        long.extend_from_slice(b"code: ");
        assert_eq!(err.feed_gated(&long, true), Vec::<Signal>::new());
        assert!(err.prompt_armed());
        match err.take_prompt() {
            Some(Signal::Prompt(p)) => {
                assert_eq!(p.label.as_ref().unwrap().as_str(), "a".repeat(80));
            }
            other => panic!("not a prompt: {other:?}"),
        }
        assert!(!err.prompt_armed());
        let got = err.feed(b"Configured as 10.0.0.5, with SSL\n");
        assert_eq!(got, vec![Signal::Connected { ip: ip("10.0.0.5") }]);
    }
}
