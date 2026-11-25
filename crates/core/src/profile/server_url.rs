//! The server URL: a parse into [`ServerUrl`], the only way to get one.
//!
//! Accepted (closed grammar): optional `https://` (any ASCII case), then a host that is a DNS
//! name (IDN converted to punycode by UTS 46 with the STD3 rules, then 1–63-char labels of
//! `a-z 0-9 -` not starting or ending with `-`, at most 253 bytes), an IPv4 address (std's
//! parser) or a bracketed IPv6 address (std's parser), then an optional `:port` (1–5 digits,
//! 1–65535), then an optional path starting with `/` whose bytes are `A-Z a-z 0-9 - . _ ~ /` or
//! `%` and two hex digits. The stored form is `https://<host>[:<port>][<path>]`, at most 2048
//! bytes. Every input outside that grammar is refused with a [`Reason`] for `server_url`.

use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};

use idna::AsciiDenyList;

use super::field::{Field, FieldError, Reason};

/// Most bytes in a server URL, raw input and stored form alike.
pub const MAX_SERVER_URL_BYTES: usize = 2048;

const SCHEME: &str = "https";
const MAX_DNS_BYTES: usize = 253;
const MAX_LABEL_BYTES: usize = 63;

/// A validated server URL, always `https://…` (see the module docs for the grammar).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ServerUrl(String);

impl ServerUrl {
    /// The stored form, `https://…`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ServerUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ServerUrl(<redacted>)")
    }
}

impl TryFrom<&str> for ServerUrl {
    type Error = FieldError;

    fn try_from(value: &str) -> Result<Self, FieldError> {
        parse(value)
            .map(Self)
            .map_err(|r| FieldError::new(Field::ServerUrl, r))
    }
}

fn parse(input: &str) -> Result<String, Reason> {
    if input.len() > MAX_SERVER_URL_BYTES {
        return Err(Reason::TooLong);
    }
    if input.chars().any(char::is_control) {
        return Err(Reason::ControlChar);
    }
    if input.chars().any(char::is_whitespace) {
        return Err(Reason::Whitespace);
    }
    if input.starts_with('-') {
        return Err(Reason::LeadingDash);
    }
    let rest = match input.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case(SCHEME) => rest,
        Some(_) => return Err(Reason::Scheme),
        None => input,
    };
    if rest.contains('?') {
        return Err(Reason::Query);
    }
    if rest.contains('#') {
        return Err(Reason::Fragment);
    }
    let (authority, path) = rest.find('/').map_or((rest, ""), |i| rest.split_at(i));
    if authority.contains('@') {
        return Err(Reason::UserInfo);
    }
    let (host, port) = split_authority(authority)?;
    let port = port.map(parse_port).transpose()?;
    check_path(path)?;
    let mut out = format!("{SCHEME}://{host}");
    if let Some(p) = port {
        out.push(':');
        out.push_str(&p.to_string());
    }
    out.push_str(path);
    if out.len() > MAX_SERVER_URL_BYTES {
        return Err(Reason::TooLong);
    }
    Ok(out)
}

/// Splits `host[:port]` / `[v6][:port]` and returns the stored host text and the raw port.
fn split_authority(authority: &str) -> Result<(String, Option<&str>), Reason> {
    if authority.is_empty() {
        return Err(Reason::EmptyHost);
    }
    if let Some(inner) = authority.strip_prefix('[') {
        let (v6, after) = inner.split_once(']').ok_or(Reason::UnclosedBracket)?;
        let addr: Ipv6Addr = v6.parse().map_err(|_| Reason::BadHost)?;
        let port = match after {
            "" => None,
            p => Some(p.strip_prefix(':').ok_or(Reason::BadHost)?),
        };
        return Ok((format!("[{addr}]"), port));
    }
    let (host, port) = match authority.split_once(':') {
        Some((_, p)) if p.contains(':') => return Err(Reason::BadHost),
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if host.is_empty() {
        return Err(Reason::EmptyHost);
    }
    Ok((parse_host(host)?, port))
}

fn parse_host(host: &str) -> Result<String, Reason> {
    let ascii = idna::domain_to_ascii_cow(host.as_bytes(), AsciiDenyList::STD3)
        .map_err(|_| Reason::BadHost)?;
    if let Ok(v4) = ascii.parse::<Ipv4Addr>() {
        return Ok(v4.to_string());
    }
    if ascii.is_empty() || ascii.len() > MAX_DNS_BYTES {
        return Err(Reason::BadHost);
    }
    let labels: Vec<&str> = ascii.split('.').collect();
    let ldh = |l: &&str| {
        !l.is_empty()
            && l.len() <= MAX_LABEL_BYTES
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if !labels.iter().all(ldh) {
        return Err(Reason::BadHost);
    }
    if labels
        .last()
        .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(Reason::BadHost);
    }
    Ok(ascii.into_owned())
}

fn parse_port(port: &str) -> Result<u16, Reason> {
    if port.is_empty() || port.len() > 5 || !port.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Reason::BadPort);
    }
    match port.parse::<u32>() {
        Ok(n @ 1..=65_535) => u16::try_from(n).map_err(|_| Reason::BadPort),
        _ => Err(Reason::BadPort),
    }
}

fn check_path(path: &str) -> Result<(), Reason> {
    let bytes = path.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => i += 1,
            b'%' if bytes.len() > i + 2
                && bytes[i + 1].is_ascii_hexdigit()
                && bytes[i + 2].is_ascii_hexdigit() =>
            {
                i += 3;
            }
            _ => return Err(Reason::BadPath),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn stored(s: &str) -> String {
        ServerUrl::try_from(s)
            .unwrap_or_else(|e| panic!("{s:?} refused: {e}"))
            .as_str()
            .to_owned()
    }

    fn refused(s: &str) -> Reason {
        match ServerUrl::try_from(s) {
            Ok(u) => panic!("{s:?} accepted as {}", u.as_str()),
            Err(e) => {
                assert_eq!(e.field, Field::ServerUrl);
                e.reason
            }
        }
    }

    #[test]
    fn accepted_shapes_are_stored_as_https() {
        let rows = [
            ("vpn.example.com", "https://vpn.example.com"),
            ("https://vpn.example.com", "https://vpn.example.com"),
            ("vpn.example.com:8443", "https://vpn.example.com:8443"),
            (
                "https://vpn.example.com:8443/grp",
                "https://vpn.example.com:8443/grp",
            ),
            (
                "vpn.example.com/grp/a-b_c.d~e%2F",
                "https://vpn.example.com/grp/a-b_c.d~e%2F",
            ),
            ("192.0.2.1", "https://192.0.2.1"),
            ("https://192.0.2.1:443", "https://192.0.2.1:443"),
            ("192.0.2.1/x", "https://192.0.2.1/x"),
            ("[2001:db8::1]", "https://[2001:db8::1]"),
            (
                "https://[2001:DB8:0::1]:443/x",
                "https://[2001:db8::1]:443/x",
            ),
            ("[::1]", "https://[::1]"),
            ("[::1]/", "https://[::1]/"),
            ("HTTPS://VPN.Example.COM", "https://vpn.example.com"),
            ("bücher.example", "https://xn--bcher-kva.example"),
            ("ｈ.example", "https://h.example"),
            ("vpn", "https://vpn"),
            ("h:1", "https://h:1"),
            ("h:65535", "https://h:65535"),
            ("h:0443", "https://h:443"),
        ];
        for (input, want) in rows {
            assert_eq!(stored(input), want, "{input}");
        }
    }

    #[test]
    fn refused_shapes() {
        use Reason::*;
        let rows: &[(&str, Reason)] = &[
            ("http://h", Scheme),
            ("file:///etc/passwd", Scheme),
            ("javascript:alert(1)", BadPort),
            ("javascript://h", Scheme),
            ("zzq-test-scheme://h", Scheme),
            ("user:pw@h", UserInfo),
            ("https://h:443@evil", UserInfo),
            ("h?x=1", Query),
            ("h#f", Fragment),
            ("h\n--script=/tmp/x", ControlChar),
            (" h", Whitespace),
            ("h ", Whitespace),
            ("h/a b", Whitespace),
            ("h\u{a0}", Whitespace),
            ("-h", LeadingDash),
            ("https://:443", EmptyHost),
            ("https://", EmptyHost),
            ("", EmptyHost),
            (":443", EmptyHost),
            ("https://[::1", UnclosedBracket),
            ("h\0", ControlChar),
            ("h:0", BadPort),
            ("h:65536", BadPort),
            ("h:", BadPort),
            ("h:+1", BadPort),
            ("h:123456", BadPort),
            ("h:-1", BadPort),
            ("::1", BadHost),
            ("h.", BadHost),
            ("1.2.3", BadHost),
            ("999.1.1.1", BadHost),
            ("01.2.3.4", BadHost),
            ("a.-b", BadHost),
            ("a.b-", BadHost),
            ("zz_test_host", BadHost),
            ("h%2f..", BadHost),
            ("xn--zz.example", BadHost),
            ("[fe80::1%en0]", BadHost),
            ("[::1]x", BadHost),
            ("[not-v6]", BadHost),
            ("h\\x", BadHost),
            ("https://-h", BadHost),
            ("h/a%zz", BadPath),
            ("h/a%2", BadPath),
            ("h/a;b", BadPath),
            ("h/é", BadPath),
            ("h/a:b", BadPath),
            ("h/a@b", BadPath),
        ];
        for (input, want) in rows {
            assert_eq!(refused(input), *want, "{input:?}");
        }
        let long_label = format!("{}.example", "a".repeat(64));
        assert_eq!(refused(&long_label), BadHost);
        let long_host = format!("{}.example", vec!["a".repeat(60); 5].join("."));
        assert_eq!(refused(&long_host), BadHost);
    }

    #[test]
    fn length_boundary() {
        let base = "https://h.example/";
        let ok = format!("{base}{}", "a".repeat(MAX_SERVER_URL_BYTES - base.len()));
        assert_eq!(ok.len(), 2048);
        assert_eq!(stored(&ok), ok);
        let over = format!("{ok}a");
        assert_eq!(refused(&over), Reason::TooLong);
        // Bare input of 2041 bytes: its https form is 2049 bytes.
        let bare_form = &over["https://".len()..];
        assert_eq!(bare_form.len(), 2041);
        assert_eq!(refused(bare_form), Reason::TooLong);
        // Raw input over 2048 bytes is refused before parsing (whitespace would say otherwise).
        assert_eq!(refused(&" ".repeat(2049)), Reason::TooLong);
    }

    fn label() -> impl Strategy<Value = String> {
        "[a-z0-9]([a-z0-9-]{0,10}[a-z0-9])?"
    }

    fn url() -> impl Strategy<Value = String> {
        let host = prop_oneof![
            (prop::collection::vec(label(), 1..4), "[a-z]{1,5}")
                .prop_map(|(ls, tld)| format!("{}.{tld}", ls.join("."))),
            any::<[u8; 4]>().prop_map(|o| Ipv4Addr::from(o).to_string()),
            any::<[u16; 8]>().prop_map(|s| format!("[{}]", Ipv6Addr::from(s))),
        ];
        (
            any::<bool>(),
            host,
            prop::option::of(1u16..),
            "(/[A-Za-z0-9._~-]{0,8}){0,3}",
        )
            .prop_map(|(scheme, h, port, path)| {
                let p = port.map_or_else(String::new, |p| format!(":{p}"));
                format!("{}{h}{p}{path}", if scheme { "https://" } else { "" })
            })
    }

    proptest! {
        #[test]
        fn stored_form_reparses_to_itself(input in url()) {
            let first = stored(&input);
            prop_assert!(first.starts_with("https://"));
            prop_assert_eq!(stored(&first), first);
        }
    }
}
