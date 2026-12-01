//! The `openconnect` command-line reader.
//!
//! Rules, in this order (closed list):
//!
//! 1. Over [`MAX_PASTE_BYTES`] → [`ImportError::TooLarge`]; `\r\n` becomes `\n`; any other
//!    control character than tab and line feed → [`ImportError::ControlChar`].
//! 2. **P2** The text is split by `lex`, this module's own sh-style lexer (no expansion,
//!    nothing executed). What passes is a closed list; every other character refuses the whole
//!    line with [`ImportError::ShellSyntax`] (the lexer's default branch), before any token is
//!    read:
//!    - an unquoted word character: an ASCII letter or digit, one of [`WORD_PUNCT`], a `#`
//!      inside a word, or a non-ASCII character;
//!    - a space or tab between words;
//!    - `'…'` and `"…"` quoted text and a `\`-escaped character, each holding none of
//!      [`NEVER_IN_VALUE`] and no line break (inside `"…"`, `\` escapes `"`, `\`, `$` and
//!      `` ` ``; otherwise it stays);
//!    - `\` + line break (a continuation, removed), unquoted or inside `"…"`;
//!    - a `#` that starts a word: a comment up to the end of its line;
//!    - line breaks, spaces and tabs after the last word (a trailing line break).
//!
//!    So an unquoted `|`, `&`, `;`, `<`, `>`, `(` or `)`, a line break that is neither a
//!    continuation nor trailing, and a quoted or escaped `|`, `;`, `<`, `>` or line break refuse
//!    the line, in the `openconnect` token, the `sudo` before it and every argument alike. An open
//!    quote or a `\` at the end → [`ImportError::MissingQuote`]; no word →
//!    [`ImportError::Empty`].
//! 3. **P1**: one leading `sudo` is dropped; the next token's last `/`-segment must be
//!    `openconnect` (dropped), else [`ImportError::NotOpenconnectCommand`].
//! 4. **P3** `--` makes the rest positional; **P4** each option is looked up by exact name in
//!    [`OPTIONS`] (openconnect 9.21's `--help` list). A mapped option's value is read; any other
//!    option is listed by name only and its value is dropped. An option not in the table is
//!    listed by name and assumed to take a value (`--x=v`, or the next token when it does not
//!    start with `-`), so its value never becomes the server.
//! 5. **P5** a mapped option given again: the last one wins, each earlier one is listed
//!    [`Why::Overridden`] (`-g` and `--usergroup` are one option).
//! 6. **P6** servers are the positionals plus the `--server` values: none →
//!    [`ImportError::NoServer`], more than one → [`ImportError::MoreThanOneServer`].
//! 7. **P7** a user group goes through [`with_user_group`]; the candidate is named after its
//!    server's `host[:port]` (cut to 64 chars) and checked by [`check_candidate`].

use super::usergroup::{UserGroup, with_user_group};
use super::{
    FlagName, ImportError, ImportReport, Item, MAX_PASTE_BYTES, Shown, Why, check_candidate,
};
use crate::profile::{
    Field, FieldError, MAX_NAME_CHARS, PIN_PREFIX, ProfileInput, Reason, ServerUrl,
};

/// What an option is (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `--protocol` → `protocol`.
    Protocol,
    /// `-u/--user` → `username`.
    User,
    /// `--authgroup` → `auth_group`.
    AuthGroup,
    /// `-g/--usergroup` → the server's URL path.
    UserGroup,
    /// `--server` → the server.
    Server,
    /// `--servercert` → `server_fingerprint` (a `pin-sha256:` value).
    ServerCert,
    /// `--reconnect-timeout` → `reconnect_timeout_secs`.
    ReconnectTimeout,
    /// An option that carries a secret or a script; listed, its value never read.
    Secret,
    /// Any other known option; listed, its value dropped.
    Other,
}

/// One openconnect option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opt {
    /// The long name, with `--`.
    pub long: &'static str,
    /// The short letter, if any.
    pub short: Option<char>,
    /// Whether it takes a value.
    pub value: bool,
    /// What it is.
    pub kind: Kind,
}

const fn o(long: &'static str, short: Option<char>, value: bool, kind: Kind) -> Opt {
    Opt {
        long,
        short,
        value,
        kind,
    }
}

/// openconnect 9.21's options (`openconnect --help`), closed list.
pub const OPTIONS: &[Opt] = &[
    o("--protocol", None, true, Kind::Protocol),
    o("--user", Some('u'), true, Kind::User),
    o("--authgroup", None, true, Kind::AuthGroup),
    o("--usergroup", Some('g'), true, Kind::UserGroup),
    o("--server", None, true, Kind::Server),
    o("--servercert", None, true, Kind::ServerCert),
    o("--reconnect-timeout", None, true, Kind::ReconnectTimeout),
    o("--passwd-on-stdin", None, false, Kind::Secret),
    o("--form-entry", Some('F'), true, Kind::Secret),
    o("--key-password", Some('p'), true, Kind::Secret),
    o("--token-secret", None, true, Kind::Secret),
    o("--cookie", Some('C'), true, Kind::Secret),
    o("--cookie-on-stdin", None, false, Kind::Secret),
    o("--script", Some('s'), true, Kind::Secret),
    o("--script-tun", Some('S'), false, Kind::Secret),
    o("--mca-key-password", None, true, Kind::Secret),
    o("--config", None, true, Kind::Other),
    o("--version", Some('V'), false, Kind::Other),
    o("--help", Some('h'), false, Kind::Other),
    o("--no-passwd", None, false, Kind::Other),
    o("--non-inter", None, false, Kind::Other),
    o("--certificate", Some('c'), true, Kind::Other),
    o("--sslkey", Some('k'), true, Kind::Other),
    o("--cert-expire-warning", Some('e'), true, Kind::Other),
    o("--external-browser", None, true, Kind::Other),
    o("--key-password-from-fsid", None, false, Kind::Other),
    o("--token-mode", None, true, Kind::Other),
    o("--no-system-trust", None, false, Kind::Other),
    o("--cafile", None, true, Kind::Other),
    o("--proxy", Some('P'), true, Kind::Other),
    o("--proxy-auth", None, true, Kind::Other),
    o("--no-proxy", None, false, Kind::Other),
    o("--libproxy", None, false, Kind::Other),
    o("--resolve", None, true, Kind::Other),
    o("--sni", None, true, Kind::Other),
    o("--passtos", None, false, Kind::Other),
    o("--dtls-local-port", None, true, Kind::Other),
    o("--authenticate", None, false, Kind::Other),
    o("--cookieonly", None, false, Kind::Other),
    o("--printcookie", None, false, Kind::Other),
    o("--background", Some('b'), false, Kind::Other),
    o("--pid-file", None, true, Kind::Other),
    o("--setuid", Some('U'), true, Kind::Other),
    o("--syslog", Some('l'), false, Kind::Other),
    o("--verbose", Some('v'), false, Kind::Other),
    o("--quiet", Some('q'), false, Kind::Other),
    o("--dump-http-traffic", None, false, Kind::Other),
    o("--timestamp", None, false, Kind::Other),
    o("--interface", Some('i'), true, Kind::Other),
    o("--disable-ipv6", None, false, Kind::Other),
    o("--xmlconfig", Some('x'), true, Kind::Other),
    o("--mtu", Some('m'), true, Kind::Other),
    o("--base-mtu", None, true, Kind::Other),
    o("--deflate", Some('d'), false, Kind::Other),
    o("--no-deflate", Some('D'), false, Kind::Other),
    o("--force-dpd", None, true, Kind::Other),
    o("--pfs", None, false, Kind::Other),
    o("--no-dtls", None, false, Kind::Other),
    o("--dtls-ciphers", None, true, Kind::Other),
    o("--queue-len", Some('Q'), true, Kind::Other),
    o("--useragent", None, true, Kind::Other),
    o("--local-hostname", None, true, Kind::Other),
    o("--os", None, true, Kind::Other),
    o("--version-string", None, true, Kind::Other),
    o("--csd-user", None, true, Kind::Other),
    o("--csd-wrapper", None, true, Kind::Other),
    o("--force-trojan", None, true, Kind::Other),
    o("--no-external-auth", None, false, Kind::Other),
    o("--no-http-keepalive", None, false, Kind::Other),
    o("--no-xmlpost", None, false, Kind::Other),
    o("--allow-insecure-crypto", None, false, Kind::Other),
    o("--mca-certificate", None, true, Kind::Other),
    o("--mca-key", None, true, Kind::Other),
];

/// Long-name prefixes of unknown options listed as [`Why::SecretOption`].
pub const SECRET_PREFIXES: [&str; 4] = ["--passwd", "--cookie", "--token-secret", "--script"];

fn by_long(name: &str) -> Option<&'static Opt> {
    OPTIONS.iter().find(|o| o.long == name)
}

fn by_short(c: char) -> Option<&'static Opt> {
    OPTIONS.iter().find(|o| o.short == Some(c))
}

/// The shown name of an unknown option (`--` + `[a-z0-9][a-z0-9-]*`, or `-` + one ASCII
/// alphanumeric), else [`FlagName::Unrecognised`].
fn unknown_name(name: &str) -> FlagName {
    let ok = if let Some(rest) = name.strip_prefix("--") {
        rest.chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && rest
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    } else {
        let mut chars = name.chars();
        chars.next() == Some('-')
            && chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
            && chars.next().is_none()
    };
    if ok {
        FlagName::Unknown(Shown::new(name))
    } else {
        FlagName::Unrecognised
    }
}

/// The mapped values seen so far (P5: last wins).
#[derive(Default)]
struct Mapped {
    protocol: Option<String>,
    user: Option<String>,
    auth_group: Option<String>,
    user_group: Option<String>,
    server_cert: Option<String>,
    reconnect: Option<String>,
    servers: Vec<String>,
}

struct Walk {
    mapped: Mapped,
    report: ImportReport,
}

impl Walk {
    fn listed(&mut self, opt: &Opt, why: Why) {
        self.report.skip(Item::Flag(FlagName::Known(opt.long)), why);
    }

    /// A known option with its value (`None` when the line ended before it).
    fn apply(&mut self, opt: &'static Opt, value: Option<String>) {
        let Some(value) = value else {
            if opt.value {
                self.listed(opt, Why::MissingValue);
            } else {
                let why = if opt.kind == Kind::Secret {
                    Why::SecretOption
                } else {
                    Why::UnsupportedOption
                };
                self.listed(opt, why);
            }
            return;
        };
        let slot = match opt.kind {
            Kind::Protocol => &mut self.mapped.protocol,
            Kind::User => &mut self.mapped.user,
            Kind::AuthGroup => &mut self.mapped.auth_group,
            Kind::UserGroup => &mut self.mapped.user_group,
            Kind::ReconnectTimeout => &mut self.mapped.reconnect,
            Kind::Server => {
                self.mapped.servers.push(value);
                return;
            }
            Kind::ServerCert => {
                if !value.starts_with(PIN_PREFIX) {
                    self.listed(opt, Why::NotPinSha256);
                    return;
                }
                &mut self.mapped.server_cert
            }
            Kind::Secret => {
                self.listed(opt, Why::SecretOption);
                return;
            }
            Kind::Other => {
                self.listed(opt, Why::UnsupportedOption);
                return;
            }
        };
        let earlier = slot.replace(value).is_some();
        if earlier {
            self.listed(opt, Why::Overridden);
        }
    }

    fn unknown(&mut self, name: &str) {
        let why = if SECRET_PREFIXES.iter().any(|p| name.starts_with(p)) {
            Why::SecretOption
        } else {
            Why::UnsupportedOption
        };
        self.report.skip(Item::Flag(unknown_name(name)), why);
    }
}

fn takes_next(tokens: &[String], i: &mut usize) -> Option<String> {
    let v = tokens.get(*i).cloned();
    if v.is_some() {
        *i += 1;
    }
    v
}

/// Drops the next token when it does not start with `-` (an unknown option's assumed value).
fn drop_value(tokens: &[String], i: &mut usize) {
    if tokens.get(*i).is_some_and(|t| !t.starts_with('-')) {
        *i += 1;
    }
}

/// The unquoted characters a word may hold besides ASCII letters, digits and non-ASCII
/// characters (closed list; `#` only inside a word).
pub const WORD_PUNCT: &str = "!#$%*+,-./:=?@[]^_`{}~";

/// The characters a quoted or escaped value never holds (besides a line break).
pub const NEVER_IN_VALUE: [char; 4] = ['|', ';', '<', '>'];

/// Whether `c` passes as an unquoted word character.
fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || WORD_PUNCT.contains(c) || (!c.is_ascii() && !c.is_control())
}

/// A quoted or escaped character: kept, unless it is a line break, another control character
/// than tab, or in [`NEVER_IN_VALUE`].
fn value_char(word: &mut String, c: char) -> Result<(), ImportError> {
    if (c.is_control() && c != '\t') || NEVER_IN_VALUE.contains(&c) {
        return Err(ImportError::ShellSyntax);
    }
    word.push(c);
    Ok(())
}

/// P2: splits `text` (control characters already refused) into words (see the module docs).
///
/// # Errors
///
/// [`ImportError::ShellSyntax`] for anything outside the closed list,
/// [`ImportError::MissingQuote`] for an open quote or a final `\`, [`ImportError::Empty`] for no
/// word.
fn lex(text: &str) -> Result<Vec<String>, ImportError> {
    let mut tokens = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => tokens.extend(word.take()),
            '\n' => {
                tokens.extend(word.take());
                if chars.all(|c| matches!(c, ' ' | '\t' | '\n')) {
                    break;
                }
                return Err(ImportError::ShellSyntax);
            }
            '\\' => match chars.next() {
                Some('\n') => {}
                Some(e) => value_char(word.get_or_insert_with(String::new), e)?,
                None => return Err(ImportError::MissingQuote),
            },
            '\'' => {
                let w = word.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(q) => value_char(w, q)?,
                        None => return Err(ImportError::MissingQuote),
                    }
                }
            }
            '"' => {
                let w = word.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some('\n') => {}
                            Some(e @ ('"' | '\\' | '$' | '`')) => w.push(e),
                            Some(e) => {
                                w.push('\\');
                                value_char(w, e)?;
                            }
                            None => return Err(ImportError::MissingQuote),
                        },
                        Some(q) => value_char(w, q)?,
                        None => return Err(ImportError::MissingQuote),
                    }
                }
            }
            '#' if word.is_none() => while chars.next_if(|&n| n != '\n').is_some() {},
            c if word_char(c) => word.get_or_insert_with(String::new).push(c),
            _ => return Err(ImportError::ShellSyntax),
        }
    }
    tokens.extend(word);
    if tokens.is_empty() {
        return Err(ImportError::Empty);
    }
    Ok(tokens)
}

fn tokens_of(text: &str) -> Result<Vec<String>, ImportError> {
    if text.len() > MAX_PASTE_BYTES {
        return Err(ImportError::TooLarge);
    }
    let text = text.replace("\r\n", "\n");
    if text
        .chars()
        .any(|c| c.is_control() && c != '\t' && c != '\n')
    {
        return Err(ImportError::ControlChar);
    }
    lex(&text)
}

/// P1: the tokens after `[sudo] openconnect`.
fn arguments(mut tokens: Vec<String>) -> Result<Vec<String>, ImportError> {
    let mut start = 0;
    if tokens.first().is_some_and(|t| t == "sudo") {
        start = 1;
    }
    let is_openconnect = tokens
        .get(start)
        .is_some_and(|t| t.rsplit('/').next() == Some("openconnect"));
    if !is_openconnect {
        return Err(ImportError::NotOpenconnectCommand);
    }
    Ok(tokens.split_off(start + 1))
}

fn walk(args: &[String]) -> Walk {
    let mut w = Walk {
        mapped: Mapped::default(),
        report: ImportReport::default(),
    };
    let mut i = 0;
    while let Some(token) = args.get(i) {
        i += 1;
        if token == "--" {
            w.mapped.servers.extend(args[i..].iter().cloned());
            break;
        }
        if token.starts_with("--") {
            let long = token.as_str();
            let (name, inline) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_owned())),
                None => (long, None),
            };
            match by_long(name) {
                Some(opt) if opt.value => {
                    let value = inline.or_else(|| takes_next(args, &mut i));
                    w.apply(opt, value);
                }
                Some(opt) => w.apply(opt, None),
                None => {
                    if inline.is_none() {
                        drop_value(args, &mut i);
                    }
                    w.unknown(name);
                }
            }
        } else if token.len() > 1 && token.starts_with('-') {
            let cluster: Vec<char> = token.chars().skip(1).collect();
            let mut k = 0;
            while let Some(&c) = cluster.get(k) {
                k += 1;
                let rest: String = cluster[k..].iter().collect();
                match by_short(c) {
                    Some(opt) if opt.value => {
                        let value = if rest.is_empty() {
                            takes_next(args, &mut i)
                        } else {
                            Some(rest)
                        };
                        w.apply(opt, value);
                        break;
                    }
                    Some(opt) => w.apply(opt, None),
                    None => {
                        if rest.is_empty() {
                            drop_value(args, &mut i);
                        }
                        w.unknown(&format!("-{c}"));
                        break;
                    }
                }
            }
        } else {
            w.mapped.servers.push(token.clone());
        }
    }
    w
}

/// The candidate's name: the authority (`host[:port]`) of a stored server URL, cut to 64 chars.
fn name_of(url: &ServerUrl) -> String {
    let rest = url
        .as_str()
        .strip_prefix("https://")
        .unwrap_or(url.as_str());
    let authority = rest.split('/').next().unwrap_or(rest);
    authority.chars().take(MAX_NAME_CHARS).collect()
}

fn build(w: Walk) -> Result<ImportReport, ImportError> {
    let Walk { mapped, mut report } = w;
    let mut servers = mapped.servers;
    if servers.len() > 1 {
        return Err(ImportError::MoreThanOneServer);
    }
    let Some(mut server) = servers.pop() else {
        return Err(ImportError::NoServer);
    };
    let refuse = |mut report: ImportReport, e: FieldError| {
        report.skip(Item::CommandLine, Why::Invalid(e));
        Ok(report)
    };
    if let Some(group) = mapped.user_group {
        let listed = |why| (Item::Flag(FlagName::Known("--usergroup")), why);
        match with_user_group(&server, &group) {
            UserGroup::Applied(s) => server = s,
            UserGroup::ServerHasPath => {
                let (i, w) = listed(Why::ServerHasPath);
                report.skip(i, w);
            }
            UserGroup::Empty => {
                let (i, w) = listed(Why::MissingValue);
                report.skip(i, w);
            }
            UserGroup::ServerRefused => {}
            UserGroup::Invalid(e) => return refuse(report, e),
        }
    }
    let url = match ServerUrl::try_from(server.as_str()) {
        Ok(u) => u,
        Err(e) => return refuse(report, e),
    };
    let reconnect = match mapped.reconnect.as_deref().map(str::parse::<i64>) {
        None => None,
        Some(Ok(n)) => Some(n),
        Some(Err(_)) => {
            return refuse(
                report,
                FieldError::new(Field::ReconnectTimeoutSecs, Reason::BadFormat),
            );
        }
    };
    let name = name_of(&url);
    let input = ProfileInput {
        name: name.clone(),
        server_url: server,
        protocol: Some(mapped.protocol.unwrap_or_else(|| "anyconnect".to_owned())),
        username: mapped.user.unwrap_or_default(),
        auth_group: mapped.auth_group,
        reconnect_timeout_secs: reconnect,
        server_fingerprint: mapped.server_cert,
        auth: None,
        routing: crate::profile::RoutingInput::default(),
        dns: crate::profile::DnsInput::default(),
        kill_switch: false,
        allow_lan: false,
    };
    match check_candidate(&input) {
        Ok(()) => report.push_candidate(input, Shown::new(&name)),
        Err(e) => report.skip(Item::CommandLine, Why::Invalid(e)),
    }
    Ok(report)
}

/// Reads one pasted `openconnect` command line (see the module docs).
///
/// # Errors
///
/// The [`ImportError`] that refuses the whole line.
pub fn parse_command_line(text: &str) -> Result<ImportReport, ImportError> {
    let args = arguments(tokens_of(text)?)?;
    build(walk(&args)).map(ImportReport::finish)
}
