//! The Agent's single sign-on run (task 020): the `openconnect --authenticate` argument list and
//! the rule that takes the Session cookie from its stdout. Pure: the Agent's `platform/sso`
//! spawns the process and its `runtime/sso` feeds the reader.
//!
//! The argv ([`authenticate_args`], the only builder of [`AuthArgs`]) is exactly these 8 tokens,
//! from an [`SsoProfile`]'s validated Server fingerprint and server URL:
//! `--protocol=anyconnect`, `--authenticate`, `--external-browser=/usr/bin/open`, `--non-inter`,
//! `--servercert=<pin>`, `--useragent=OpenConnect UI/<version>`, `--`, `<server URL>`.
//!
//! The stdout rule ([`SignInReader`]): a line ended by `\n` (at most [`MAX_LINE`] bytes, so the
//! value holds at most 4087 bytes) that is `COOKIE='` + `v` + `'`, where `v` passes 008's
//! cookie rule ([`check_cookie`]) and holds none of [`SHELL_BYTES`], gives the cookie. The first
//! such line wins. Every other line (`HOST=`, `CONNECT_URL=`, `FINGERPRINT=`, `RESOLVE=`, a cut
//! line, a last line with no `\n`, a `COOKIE=` line that breaks the rule) is dropped and only
//! counted. Nothing here logs.

use std::fmt;
use std::time::Duration;

use super::parser::{LineEnd, LineReader};
use crate::credentials::{SessionCookie, check_cookie};
use crate::profile::SsoProfile;

#[cfg(doc)]
use super::parser::MAX_LINE;

/// How long a sign-in may take, from the spawn: 5 minutes.
pub const SSO_DEADLINE: Duration = Duration::from_secs(300);

/// The program openconnect runs with the sign-in URL (`--external-browser`).
pub const EXTERNAL_BROWSER: &str = "/usr/bin/open";

/// The one environment variable the sign-in process gets (`PATH`).
pub const SSO_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// The fixed `--useragent` value: `OpenConnect UI/<version>`; it carries no user data.
pub const USER_AGENT: &str = concat!("OpenConnect UI/", env!("CARGO_PKG_VERSION"));

/// The bytes a `COOKIE=` value of the `--authenticate` output may not hold, on top of 008's rule
/// (closed list): space and `` ` $ ; | & < > ( ) \ ``.
pub const SHELL_BYTES: [u8; 11] = *b" `$;|&<>()\\";

const COOKIE_PREFIX: &[u8] = b"COOKIE='";

/// The `--authenticate` argument list (see the module docs). Its field is private and
/// [`authenticate_args`] is its only builder. `Debug` prints the token count only.
///
/// ```compile_fail
/// let a = ocui_core::openconnect::sso::AuthArgs([const { String::new() }; 8]);
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct AuthArgs([String; 8]);

impl AuthArgs {
    /// The tokens, in order.
    #[must_use]
    pub const fn tokens(&self) -> &[String; 8] {
        &self.0
    }
}

impl fmt::Debug for AuthArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AuthArgs({} tokens)", self.0.len())
    }
}

/// The `--authenticate` argv of `profile` (see the module docs).
#[must_use]
pub fn authenticate_args(profile: &SsoProfile) -> AuthArgs {
    let pinned = profile.pinned();
    AuthArgs([
        "--protocol=anyconnect".to_owned(),
        "--authenticate".to_owned(),
        format!("--external-browser={EXTERNAL_BROWSER}"),
        "--non-inter".to_owned(),
        format!("--servercert={}", pinned.pin().as_str()),
        format!("--useragent={USER_AGENT}"),
        "--".to_owned(),
        pinned.profile().fields().server_url().as_str().to_owned(),
    ])
}

/// How a sign-in ended (closed list). `Debug` prints the kind only.
#[derive(PartialEq, Eq)]
pub enum SignInEnd {
    /// A cookie line passed the rule.
    Cookie(SessionCookie),
    /// stdout ended with no cookie line that passed the rule.
    Exited,
    /// [`SSO_DEADLINE`] (or the injected deadline) passed.
    TimedOut,
    /// The user chose `Cancel sign-in`, or the Agent quit.
    Cancelled,
}

impl SignInEnd {
    /// The kind, for logs: `cookie`, `exited`, `timed_out`, `cancelled`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Cookie(_) => "cookie",
            Self::Exited => "exited",
            Self::TimedOut => "timed_out",
            Self::Cancelled => "cancelled",
        }
    }
}

impl fmt::Debug for SignInEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SignInEnd({})", self.kind())
    }
}

/// The cookie of one complete line, by the rule in the module docs; `None` for every other line.
fn cookie_of(line: &[u8], end: LineEnd) -> Option<SessionCookie> {
    if end != LineEnd::Newline {
        return None;
    }
    let value = line.strip_prefix(COOKIE_PREFIX)?.strip_suffix(b"'")?;
    check_cookie(value).ok()?;
    if value.iter().any(|b| SHELL_BYTES.contains(b)) {
        return None;
    }
    SessionCookie::from_bytes(value).ok()
}

/// Reads the `--authenticate` stdout and keeps the first cookie (see the module docs).
#[derive(Debug, Default)]
pub struct SignInReader {
    lines: LineReader,
    cookie: Option<SessionCookie>,
    found: bool,
    dropped: u64,
}

impl SignInReader {
    /// An empty reader.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds one read chunk; returns the cookie once the first line that passes the rule is
    /// complete (and on every later call, `None`: the cookie is handed out once).
    pub fn feed(&mut self, bytes: &[u8]) -> Option<SessionCookie> {
        let Self {
            lines,
            cookie,
            found,
            dropped,
        } = self;
        lines.feed(bytes, |line, end| {
            if *found {
                *dropped = dropped.saturating_add(1);
                return;
            }
            match cookie_of(line, end) {
                Some(c) => {
                    *cookie = Some(c);
                    *found = true;
                }
                None => *dropped = dropped.saturating_add(1),
            }
        });
        self.cookie.take()
    }

    /// At EOF: a pending line with no `\n` is dropped (and counted).
    pub fn finish(&mut self) {
        let dropped = &mut self.dropped;
        self.lines
            .finish(|_, _| *dropped = dropped.saturating_add(1));
    }

    /// The lines dropped so far (saturating).
    #[must_use]
    pub const fn dropped_lines(&self) -> u64 {
        self.dropped
    }
}

#[cfg(test)]
mod tests {
    use secrecy::ExposeSecret;

    use super::*;
    use crate::profile::{
        PinnedProfile, Profile, ProfileFields, ProfileId, ProfileInput, ServerUrl,
    };

    const PIN: &str = "pin-sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

    fn sso(username: &str) -> SsoProfile {
        let fields = ProfileFields::parse(&ProfileInput {
            name: "Work".into(),
            server_url: "https://vpn.example.com/sso".into(),
            protocol: Some("anyconnect".into()),
            username: username.into(),
            auth_group: Some("PLANTEDgroup".into()),
            reconnect_timeout_secs: Some(30),
            server_fingerprint: Some(PIN.into()),
            auth: Some("sso".into()),
            routing: crate::profile::RoutingInput::default(),
            dns: crate::profile::DnsInput::default(),
            allow_lan: false,
            kill_switch: false,
        })
        .unwrap();
        let pinned = PinnedProfile::try_from(Profile::new(ProfileId::new_v4(), fields)).unwrap();
        SsoProfile::try_from(pinned).unwrap()
    }

    /// T8: the whole argv, compared as one array; no Profile text other than the pin and the
    /// server reaches it.
    #[test]
    fn argv_is_exactly_the_closed_list() {
        let args = authenticate_args(&sso("PLANTEDuser"));
        let want = [
            "--protocol=anyconnect".to_owned(),
            "--authenticate".to_owned(),
            "--external-browser=/usr/bin/open".to_owned(),
            "--non-inter".to_owned(),
            format!("--servercert={PIN}"),
            format!("--useragent=OpenConnect UI/{}", env!("CARGO_PKG_VERSION")),
            "--".to_owned(),
            "https://vpn.example.com/sso".to_owned(),
        ];
        assert_eq!(args.tokens(), &want);
        for t in args.tokens() {
            assert!(!t.contains("PLANTED"), "{t}");
        }
        assert_eq!(
            USER_AGENT,
            format!("OpenConnect UI/{}", env!("CARGO_PKG_VERSION"))
        );
    }

    /// T10: a server starting with `-` never parses, and the server comes after `--`.
    #[test]
    fn dash_server_is_refused_and_url_is_after_double_dash() {
        assert!(ServerUrl::try_from("-x").is_err());
        let args = authenticate_args(&sso("u"));
        assert_eq!(args.tokens()[6], "--");
        assert!(args.tokens()[7].starts_with("https://"));
    }

    /// T15a.
    #[test]
    fn deadline_is_five_minutes() {
        assert_eq!(SSO_DEADLINE, Duration::from_secs(300));
    }

    fn read_all(chunks: &[&[u8]]) -> (Option<String>, u64) {
        let mut r = SignInReader::new();
        let mut got = None;
        for c in chunks {
            if let Some(cookie) = r.feed(c) {
                assert!(got.is_none(), "a second cookie");
                got = Some(cookie.expose_secret().to_owned());
            }
        }
        r.finish();
        (got, r.dropped_lines())
    }

    /// T11: openconnect's other lines are dropped; the first valid cookie wins, whole or byte by
    /// byte.
    #[test]
    fn first_valid_cookie_wins() {
        let out: &[u8] = b"HOST='10.0.0.1'\nCONNECT_URL='https://vpn.example.com'\nCOOKIE='abc@123'\nFINGERPRINT='pin-sha256:x'\nCOOKIE='second'\nRESOLVE='vpn.example.com:10.0.0.1'\n";
        assert_eq!(read_all(&[out]), (Some("abc@123".into()), 5));
        let bytes: Vec<&[u8]> = out.chunks(1).collect();
        assert_eq!(read_all(&bytes).0.as_deref(), Some("abc@123"));
        // An invalid line first, then a valid one: the valid one.
        let (c, d) = read_all(&[b"COOKIE='a b'\nCOOKIE='ok'\n"]);
        assert_eq!((c.as_deref(), d), (Some("ok"), 1));
    }

    /// T12: every refused shape gives no cookie and is counted.
    #[test]
    fn refused_cookie_lines() {
        let mut rows: Vec<(String, Vec<u8>)> = vec![
            ("unquoted".into(), b"COOKIE=abc\n".to_vec()),
            ("escaped quote".into(), b"COOKIE='a'\\''b'\n".to_vec()),
            ("trailing text".into(), b"COOKIE='abc'x\n".to_vec()),
            (
                "trailing hash (made up here)".into(),
                b"COOKIE='abc'#\n".to_vec(),
            ),
            ("double quotes".into(), b"COOKIE=\"abc\"\n".to_vec()),
            ("leading space".into(), b" COOKIE='abc'\n".to_vec()),
            ("export".into(), b"export COOKIE='abc'\n".to_vec()),
            (
                "other name (made up here)".into(),
                b"XCOOKIE='abc'\n".to_vec(),
            ),
            ("empty".into(), b"COOKIE=''\n".to_vec()),
            ("edge space".into(), b"COOKIE=' abc'\n".to_vec()),
            ("control byte".into(), b"COOKIE='a\x01b'\n".to_vec()),
            ("non-ASCII".into(), b"COOKIE='a\xffb'\n".to_vec()),
            ("no newline at EOF".into(), b"COOKIE='abc'".to_vec()),
            ("CR before LF".into(), b"COOKIE='abc'\r\n".to_vec()),
        ];
        for b in SHELL_BYTES {
            let mut line = b"COOKIE='a".to_vec();
            line.push(b);
            line.extend_from_slice(b"b'\n");
            rows.push((format!("shell byte {:?}", char::from(b)), line));
        }
        let mut long = b"COOKIE='".to_vec();
        long.extend(std::iter::repeat_n(b'a', 4088));
        long.extend_from_slice(b"'\n");
        rows.push(("4088-byte value (cut)".into(), long));
        for (name, bytes) in rows {
            let (c, d) = read_all(&[&bytes]);
            assert_eq!(c, None, "{name}");
            assert_eq!(d, 1, "{name}");
        }
    }

    /// T12: the boundary of the line cap, and a 1 MiB line followed by a valid one.
    #[test]
    fn line_cap_boundary_and_huge_line() {
        let mut max = b"COOKIE='".to_vec();
        max.extend(std::iter::repeat_n(b'a', 4087));
        max.extend_from_slice(b"'\n");
        assert_eq!(read_all(&[&max]).0.map(|c| c.len()), Some(4087));
        let mut huge = vec![b'x'; 1024 * 1024];
        huge.extend_from_slice(b"\nCOOKIE='ok'\n");
        let mut r = SignInReader::new();
        let c = r.feed(&huge).map(|c| c.expose_secret().to_owned());
        assert_eq!(c.as_deref(), Some("ok"));
        assert_eq!(r.dropped_lines(), 1);
        assert_eq!(r.lines.capacity(), 4096);
    }

    /// T42: `Debug` holds no server, pin or cookie.
    #[test]
    fn debug_prints_no_value() {
        let p = sso("u");
        let args = authenticate_args(&p);
        let end = SignInEnd::Cookie(SessionCookie::from_bytes(b"PLANTED-cookie-020").unwrap());
        for text in [
            format!("{p:?}"),
            format!("{args:?}"),
            format!("{end:?}"),
            format!("{:?}", SignInReader::new()),
        ] {
            for m in ["vpn.example", "pin-sha256", "PLANTED"] {
                assert!(!text.contains(m), "{m} in {text}");
            }
        }
        assert_eq!(format!("{args:?}"), "AuthArgs(8 tokens)");
        assert_eq!(format!("{end:?}"), "SignInEnd(cookie)");
        assert_eq!(SignInEnd::Exited.kind(), "exited");
        assert_eq!(SignInEnd::TimedOut.kind(), "timed_out");
        assert_eq!(SignInEnd::Cancelled.kind(), "cancelled");
    }

    /// T9: only an `sso` + `anyconnect` pinned Profile becomes an [`SsoProfile`].
    #[test]
    fn sso_profile_try_from_table() {
        let pinned = sso("u").into_pinned();
        let password = Profile::new(
            pinned.profile().id(),
            pinned
                .profile()
                .fields()
                .with_auth_unchecked(crate::profile::Auth::Password),
        );
        let password = PinnedProfile::try_from(password).unwrap();
        assert!(SsoProfile::try_from(password).is_err());
        let mut input = pinned.profile().fields().to_input();
        input.protocol = Some("gp".into());
        input.auth = None;
        let gp = ProfileFields::parse(&input)
            .unwrap()
            .with_auth_unchecked(crate::profile::Auth::Sso);
        let gp = PinnedProfile::try_from(Profile::new(ProfileId::new_v4(), gp)).unwrap();
        assert!(SsoProfile::try_from(gp).is_err());
        assert!(SsoProfile::try_from(pinned).is_ok());
    }
}
