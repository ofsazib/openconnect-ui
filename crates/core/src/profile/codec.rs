//! The `profiles.toml` codec.
//!
//! Reading parses the text into toml's spanned table (`toml::de::DeTable`) and walks it against
//! closed key lists: top level `schema_version` and `profile`; in each `[[profile]]` table the
//! thirteen keys of [`PROFILE_KEYS`] (`schema_version = 5`), the eleven of [`PROFILE_KEYS_V4`]
//! (`schema_version = 4`), the ten of [`PROFILE_KEYS_V3`]
//! (`schema_version = 3`), the nine of [`PROFILE_KEYS_V2`] (`schema_version = 2`) or the eight
//! of [`PROFILE_KEYS_V1`] (`schema_version = 1`); a v1 Profile gets `auth = "password"` (task
//! 020), a v1 or v2 Profile gets `routing` mode `server` with empty lists (task 025) and a v1, v2
//! or v3 Profile gets `dns` mode `server` with empty lists (task 026); a v1–v4 Profile gets
//! `kill_switch = false` and `allow_lan = false` (task 032), and in a v5 Profile each of those
//! two keys is optional (absent: `false`) and must be a boolean. A v3, v4 or v5 Profile's
//! `routing` value is a table (a `[profile.routing]` sub-table or an inline table) holding only
//! the keys of [`ROUTING_KEYS`]: `mode` (a string), `include` and `extra` (arrays of strings);
//! each is optional (absent: `server`, empty). A v4 or v5 Profile's `dns` value is a table holding only
//! the keys of [`DNS_KEYS`]: `mode` (a string), `servers` and `search_domains` (arrays of
//! strings); each is optional (absent: `server`, empty). Any other key fails with
//! [`LoadError::UnknownKey`]. Values go through [`ProfileFields::parse`] and
//! [`ProfileId::parse`]; a refused route, DNS server or search domain entry is reported at its
//! own line. Errors carry line numbers, field
//! names, reasons and ids, and no value from the file (toml's own error messages are dropped,
//! since they quote the source); an unknown key's name is kept only under the rule on
//! [`LoadError`].
//!
//! Writing serialises a private struct holding exactly the v5 keys (`auth`, `kill_switch`,
//! `allow_lan`, a `routing` table and a `dns` table, each table with all three of its keys, on
//! every Profile).

use std::collections::HashSet;
use std::ops::Range;

use serde::Serialize;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::dns::Dns;
use super::field::{Field, Reason};
use super::model::{Profile, ProfileFields, ProfileId, ProfileInput};
use super::routing::Routing;
use super::{MAX_FILE_BYTES, MAX_PROFILES, SCHEMA_VERSION};

/// The keys of a `[[profile]]` table of a `schema_version = 5` file (closed list).
pub const PROFILE_KEYS: [Field; 13] = [
    Field::Id,
    Field::Name,
    Field::ServerUrl,
    Field::Protocol,
    Field::Auth,
    Field::Username,
    Field::AuthGroup,
    Field::ReconnectTimeoutSecs,
    Field::ServerFingerprint,
    Field::Routing,
    Field::Dns,
    Field::KillSwitch,
    Field::AllowLan,
];

/// The keys of a `[[profile]]` table of a `schema_version = 4` file (closed list): the v5 keys
/// without `kill_switch` and `allow_lan`.
pub const PROFILE_KEYS_V4: [Field; 11] = [
    Field::Id,
    Field::Name,
    Field::ServerUrl,
    Field::Protocol,
    Field::Auth,
    Field::Username,
    Field::AuthGroup,
    Field::ReconnectTimeoutSecs,
    Field::ServerFingerprint,
    Field::Routing,
    Field::Dns,
];

/// The keys of a Profile's `dns` table (closed list, task 026).
pub const DNS_KEYS: [Field; 3] = [Field::DnsMode, Field::DnsServers, Field::DnsSearchDomains];

/// The keys of a `[[profile]]` table of a `schema_version = 3` file (closed list): the v4 keys
/// without `dns`.
pub const PROFILE_KEYS_V3: [Field; 10] = [
    Field::Id,
    Field::Name,
    Field::ServerUrl,
    Field::Protocol,
    Field::Auth,
    Field::Username,
    Field::AuthGroup,
    Field::ReconnectTimeoutSecs,
    Field::ServerFingerprint,
    Field::Routing,
];

/// The keys of a Profile's `routing` table (closed list, task 025).
pub const ROUTING_KEYS: [Field; 3] = [
    Field::RoutingMode,
    Field::RoutingInclude,
    Field::RoutingExtra,
];

/// The keys of a `[[profile]]` table of a `schema_version = 2` file (closed list): the v3 keys
/// without `routing`.
pub const PROFILE_KEYS_V2: [Field; 9] = [
    Field::Id,
    Field::Name,
    Field::ServerUrl,
    Field::Protocol,
    Field::Auth,
    Field::Username,
    Field::AuthGroup,
    Field::ReconnectTimeoutSecs,
    Field::ServerFingerprint,
];

/// The keys of a `[[profile]]` table of a `schema_version = 1` file (closed list): the v2 keys
/// without `auth`.
pub const PROFILE_KEYS_V1: [Field; 8] = [
    Field::Id,
    Field::Name,
    Field::ServerUrl,
    Field::Protocol,
    Field::Username,
    Field::AuthGroup,
    Field::ReconnectTimeoutSecs,
    Field::ServerFingerprint,
];

/// Why `profiles.toml` could not be read (closed list). No variant holds a value from the file;
/// `UnknownKey` holds the key only when it is 1–32 chars of `[A-Za-z0-9_-]`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum LoadError {
    /// The file is larger than 2 MiB; it was not parsed.
    #[error("profiles.toml is larger than 2 MiB")]
    TooLarge,
    /// The file could not be read.
    #[error("cannot read profiles.toml: {0}")]
    Io(std::io::ErrorKind),
    /// The path is not a regular file (a directory, FIFO, device …).
    #[error("profiles.toml is not a regular file")]
    NotRegularFile,
    /// The bytes are not UTF-8.
    #[error("profiles.toml line {line}: not UTF-8")]
    NotUtf8 {
        /// Line of the first bad byte.
        line: usize,
    },
    /// The text is not valid TOML (includes duplicate keys and nesting deeper than toml allows).
    #[error("profiles.toml{}: TOML syntax error", at_line(*.line))]
    Syntax {
        /// Line of the error, when toml reports one.
        line: Option<usize>,
    },
    /// The file has keys but no `schema_version`.
    #[error("profiles.toml: field `schema_version` is missing")]
    MissingSchemaVersion,
    /// `schema_version` is not a version this build reads.
    #[error("profiles.toml line {line}: field `schema_version`: unsupported version")]
    UnsupportedSchemaVersion {
        /// Line of the value.
        line: usize,
    },
    /// A key outside the closed lists.
    #[error("profiles.toml line {line}: unknown key{}", key_text(.key.as_deref()))]
    UnknownKey {
        /// Line of the key.
        line: usize,
        /// The key, when it is 1–32 chars of `[A-Za-z0-9_-]`.
        key: Option<String>,
    },
    /// A value of the wrong TOML type.
    #[error("profiles.toml line {line}: field `{field}`: wrong type")]
    WrongType {
        /// Line of the value.
        line: usize,
        /// The field.
        field: Field,
    },
    /// A required key is missing from a `[[profile]]` table.
    #[error("profiles.toml line {line}: field `{field}` is missing")]
    MissingField {
        /// Line of the table.
        line: usize,
        /// The field.
        field: Field,
    },
    /// A value failed its field's rule.
    #[error("profiles.toml line {line}{}: field `{field}`: {reason}", of_profile(*.id))]
    Invalid {
        /// Line of the value.
        line: usize,
        /// The Profile's id, when it parsed.
        id: Option<ProfileId>,
        /// The field.
        field: Field,
        /// Why.
        reason: Reason,
    },
    /// Two Profiles share an id.
    #[error("profiles.toml line {line} (profile {id}): field `id`: duplicate id")]
    DuplicateId {
        /// Line of the second id.
        line: usize,
        /// The id.
        id: ProfileId,
    },
    /// Two Profiles share a name, ignoring case.
    #[error(
        "profiles.toml line {line} (profile {id}): field `name`: already used by another Profile"
    )]
    DuplicateName {
        /// Line of the second name.
        line: usize,
        /// The second Profile's id.
        id: ProfileId,
    },
    /// More than 100 Profiles.
    #[error("profiles.toml: more than 100 Profiles")]
    TooManyProfiles,
}

fn at_line(line: Option<usize>) -> String {
    line.map_or_else(String::new, |l| format!(" line {l}"))
}

fn key_text(key: Option<&str>) -> String {
    key.map_or_else(String::new, |k| format!(" `{k}`"))
}

fn of_profile(id: Option<ProfileId>) -> String {
    id.map_or_else(String::new, |i| format!(" (profile {i})"))
}

/// The key as reported in [`LoadError::UnknownKey`]: itself when 1–32 chars of `[A-Za-z0-9_-]`.
pub(crate) fn safe_key(key: &str) -> Option<String> {
    let ok = (1..=32).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    ok.then(|| key.to_owned())
}

struct Lines<'a>(&'a str);

impl Lines<'_> {
    fn at(&self, offset: usize) -> usize {
        1 + self.0.get(..offset).unwrap_or(self.0).matches('\n').count()
    }
    fn of(&self, span: &Range<usize>) -> usize {
        self.at(span.start)
    }
}

/// A TOML value read as an integer.
pub(crate) enum Int {
    /// Not a TOML integer.
    Other,
    /// An integer that fits `i64`.
    Fits(i64),
    /// An integer outside `i64`.
    TooBig,
}

/// Converts a TOML integer (any form toml accepts: sign, `_`, `0x`, `0o`, `0b`) to `i64`.
pub(crate) fn integer(value: &DeValue<'_>) -> Int {
    match value {
        DeValue::Integer(i) => {
            i64::from_str_radix(i.as_str(), i.radix()).map_or(Int::TooBig, Int::Fits)
        }
        _ => Int::Other,
    }
}

/// The entries of a table, in file order.
pub(crate) fn entries<'t, 'i>(
    table: &'t DeTable<'i>,
) -> Vec<(
    &'t Spanned<std::borrow::Cow<'i, str>>,
    &'t Spanned<DeValue<'i>>,
)> {
    let mut v: Vec<_> = table.iter().collect();
    v.sort_by_key(|(k, _)| k.span().start);
    v
}

/// Reads `profiles.toml` bytes into Profiles (see the module docs).
///
/// # Errors
///
/// A [`LoadError`] naming the first refused line, key or kind.
pub fn decode(bytes: &[u8]) -> Result<Vec<Profile>, LoadError> {
    if u64::try_from(bytes.len()).map_or(true, |n| n > MAX_FILE_BYTES) {
        return Err(LoadError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|e| LoadError::NotUtf8 {
        line: 1 + std::str::from_utf8(&bytes[..e.valid_up_to()])
            .map_or(0, |ok| ok.matches('\n').count()),
    })?;
    let lines = Lines(text);
    let doc = DeTable::parse(text).map_err(|e| LoadError::Syntax {
        line: e.span().map(|s| lines.of(&s)),
    })?;
    let doc = doc.get_ref();
    if doc.is_empty() {
        return Ok(Vec::new());
    }
    let mut schema = None;
    let mut profile = None;
    for (key, value) in entries(doc) {
        match key.get_ref().as_ref() {
            "schema_version" => schema = Some(value),
            "profile" => profile = Some(value),
            _ => {}
        }
    }
    let schema = schema.ok_or(LoadError::MissingSchemaVersion)?;
    let version = match integer(schema.get_ref()) {
        Int::Other => {
            return Err(LoadError::WrongType {
                line: lines.of(&schema.span()),
                field: Field::SchemaVersion,
            });
        }
        Int::Fits(v) => Some(v),
        Int::TooBig => None,
    };
    let keys = migrate(version, doc, &lines, lines.of(&schema.span()))?;
    let Some(profile) = profile else {
        return Ok(Vec::new());
    };
    let wrong = |span: &Range<usize>| LoadError::WrongType {
        line: lines.of(span),
        field: Field::Profile,
    };
    let DeValue::Array(items) = profile.get_ref() else {
        return Err(wrong(&profile.span()));
    };
    if items.len() > MAX_PROFILES {
        return Err(LoadError::TooManyProfiles);
    }
    let mut out = Vec::with_capacity(items.len());
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for item in &**items {
        let DeValue::Table(table) = item.get_ref() else {
            return Err(wrong(&item.span()));
        };
        let (p, id_line, name_line) = decode_profile(table, keys, &lines, lines.of(&item.span()))?;
        if !ids.insert(p.id()) {
            return Err(LoadError::DuplicateId {
                line: id_line,
                id: p.id(),
            });
        }
        if !names.insert(p.fields().name().key()) {
            return Err(LoadError::DuplicateName {
                line: name_line,
                id: p.id(),
            });
        }
        out.push(p);
    }
    Ok(out)
}

/// The schema hook (closed): version 5 is read as is with [`PROFILE_KEYS`]; version 4 is
/// migrated, read with [`PROFILE_KEYS_V4`] (`kill_switch` and `allow_lan` are unknown there, and
/// every Profile gets both `false`); version 3 is
/// migrated, read with [`PROFILE_KEYS_V3`] (a `dns` key is unknown there); version 2 is
/// migrated, read with [`PROFILE_KEYS_V2`] (`routing` and `dns` are unknown there); version 1 is
/// migrated, read with [`PROFILE_KEYS_V1`] (`auth`, `routing` and `dns` are unknown there). An
/// absent `auth` is `password` and an absent `routing` or `dns` is `server` with empty lists, so
/// every migrated Profile gets those; every other version is refused.
/// Returns the Profile key list of the version. A migration for another older version goes here
/// as its own arm.
fn migrate(
    version: Option<i64>,
    doc: &DeTable<'_>,
    lines: &Lines<'_>,
    line: usize,
) -> Result<&'static [Field], LoadError> {
    let keys: &'static [Field] = match version {
        Some(SCHEMA_VERSION) => &PROFILE_KEYS,
        Some(4) => &PROFILE_KEYS_V4,
        Some(3) => &PROFILE_KEYS_V3,
        Some(2) => &PROFILE_KEYS_V2,
        Some(1) => &PROFILE_KEYS_V1,
        _ => return Err(LoadError::UnsupportedSchemaVersion { line }),
    };
    for (key, _) in entries(doc) {
        match key.get_ref().as_ref() {
            "schema_version" | "profile" => {}
            other => {
                return Err(LoadError::UnknownKey {
                    line: lines.of(&key.span()),
                    key: safe_key(other),
                });
            }
        }
    }
    Ok(keys)
}

fn decode_profile(
    table: &DeTable<'_>,
    keys: &[Field],
    lines: &Lines<'_>,
    table_line: usize,
) -> Result<(Profile, usize, usize), LoadError> {
    let mut input = ProfileInput::default();
    let mut id_raw: Option<(&str, usize)> = None;
    let mut seen: Vec<(Field, usize)> = Vec::new();
    let mut entry_lines = EntryLines::default();
    for (key, value) in entries(table) {
        let field = keys
            .iter()
            .copied()
            .find(|f| f.key() == key.get_ref().as_ref())
            .ok_or_else(|| LoadError::UnknownKey {
                line: lines.of(&key.span()),
                key: safe_key(key.get_ref()),
            })?;
        let line = lines.of(&value.span());
        seen.push((field, line));
        let wrong = LoadError::WrongType { line, field };
        if field == Field::Routing {
            decode_routing(value, lines, &mut input, &mut seen, &mut entry_lines)?;
            continue;
        }
        if field == Field::Dns {
            decode_dns(value, lines, &mut input, &mut seen, &mut entry_lines)?;
            continue;
        }
        if matches!(field, Field::KillSwitch | Field::AllowLan) {
            decode_flag(field, value.get_ref(), wrong, &mut input)?;
            continue;
        }
        if field == Field::ReconnectTimeoutSecs {
            // Outside i64 → i64::MAX, which the field's rule refuses as OutOfRange.
            input.reconnect_timeout_secs = Some(match integer(value.get_ref()) {
                Int::Other => return Err(wrong),
                Int::Fits(v) => v,
                Int::TooBig => i64::MAX,
            });
            continue;
        }
        let s = value.get_ref().as_str().ok_or(wrong)?;
        match field {
            Field::Id => id_raw = Some((s, line)),
            Field::Name => s.clone_into(&mut input.name),
            Field::ServerUrl => s.clone_into(&mut input.server_url),
            Field::Protocol => input.protocol = Some(s.to_owned()),
            Field::Auth => input.auth = Some(s.to_owned()),
            Field::Username => s.clone_into(&mut input.username),
            Field::AuthGroup => input.auth_group = Some(s.to_owned()),
            Field::ServerFingerprint => input.server_fingerprint = Some(s.to_owned()),
            _ => return Err(LoadError::UnknownKey { line, key: None }),
        }
    }
    let line_of = |f: Field| seen.iter().find(|(s, _)| *s == f).map(|(_, l)| *l);
    for required in [Field::Id, Field::Name, Field::ServerUrl, Field::Username] {
        if line_of(required).is_none() {
            return Err(LoadError::MissingField {
                line: table_line,
                field: required,
            });
        }
    }
    let (raw, id_line) = id_raw.ok_or(LoadError::MissingField {
        line: table_line,
        field: Field::Id,
    })?;
    let id = ProfileId::parse(raw).map_err(|e| LoadError::Invalid {
        line: id_line,
        id: None,
        field: e.field,
        reason: e.reason,
    })?;
    let fields = ProfileFields::parse(&input).map_err(|e| {
        // A routing or DNS refusal is reported at the refused entry's own line when there is one.
        let (entry, table) = match e.field {
            Field::RoutingMode | Field::RoutingInclude | Field::RoutingExtra => (
                Routing::check(&input.routing)
                    .err()
                    .and_then(|r| entry_lines.line(r.error.field, r.index?)),
                line_of(Field::Routing),
            ),
            Field::DnsMode | Field::DnsServers | Field::DnsSearchDomains => (
                Dns::check(&input.dns)
                    .err()
                    .and_then(|r| entry_lines.line(r.error.field, r.index?)),
                line_of(Field::Dns),
            ),
            _ => (None, None),
        };
        LoadError::Invalid {
            line: entry
                .or_else(|| line_of(e.field))
                .or(table)
                .unwrap_or(table_line),
            id: Some(id),
            field: e.field,
            reason: e.reason,
        }
    })?;
    let name_line = line_of(Field::Name).unwrap_or(table_line);
    Ok((Profile::new(id, fields), id_line, name_line))
}

/// Reads a v5 boolean key (`kill_switch` or `allow_lan`, task 032) into `input`; any other
/// TOML type is `wrong`.
fn decode_flag(
    field: Field,
    value: &DeValue<'_>,
    wrong: LoadError,
    input: &mut ProfileInput,
) -> Result<(), LoadError> {
    let b = value.as_bool().ok_or(wrong)?;
    if field == Field::KillSwitch {
        input.kill_switch = b;
    } else {
        input.allow_lan = b;
    }
    Ok(())
}

/// The line of each entry of one Profile's list keys (closed list): `routing.include`,
/// `routing.extra`, `dns.servers`, `dns.search_domains`.
#[derive(Default)]
struct EntryLines {
    include: Vec<usize>,
    extra: Vec<usize>,
    servers: Vec<usize>,
    search_domains: Vec<usize>,
}

impl EntryLines {
    fn line(&self, field: Field, index: usize) -> Option<usize> {
        match field {
            Field::RoutingInclude => self.include.get(index).copied(),
            Field::RoutingExtra => self.extra.get(index).copied(),
            Field::DnsServers => self.servers.get(index).copied(),
            Field::DnsSearchDomains => self.search_domains.get(index).copied(),
            _ => None,
        }
    }

    fn set(&mut self, field: Field, at: Vec<usize>) {
        match field {
            Field::RoutingInclude => self.include = at,
            Field::RoutingExtra => self.extra = at,
            Field::DnsServers => self.servers = at,
            Field::DnsSearchDomains => self.search_domains = at,
            _ => {}
        }
    }
}

/// Reads an array of strings: the texts and the line of each item; a value that is not an array
/// or an item that is not a string is `WrongType` for `field` at its line.
fn string_list(
    value: &Spanned<DeValue<'_>>,
    lines: &Lines<'_>,
    field: Field,
) -> Result<(Vec<String>, Vec<usize>), LoadError> {
    let wrong = |line| LoadError::WrongType { line, field };
    let DeValue::Array(items) = value.get_ref() else {
        return Err(wrong(lines.of(&value.span())));
    };
    let mut texts = Vec::with_capacity(items.len());
    let mut at = Vec::with_capacity(items.len());
    for item in &**items {
        let item_line = lines.of(&item.span());
        let s = item.get_ref().as_str().ok_or_else(|| wrong(item_line))?;
        texts.push(s.to_owned());
        at.push(item_line);
    }
    Ok((texts, at))
}

/// Reads a Profile's `dns` table (closed keys [`DNS_KEYS`]) into `input.dns` (task 026).
fn decode_dns(
    value: &Spanned<DeValue<'_>>,
    lines: &Lines<'_>,
    input: &mut ProfileInput,
    seen: &mut Vec<(Field, usize)>,
    entry_lines: &mut EntryLines,
) -> Result<(), LoadError> {
    let DeValue::Table(table) = value.get_ref() else {
        return Err(LoadError::WrongType {
            line: lines.of(&value.span()),
            field: Field::Dns,
        });
    };
    for (key, value) in entries(table) {
        let field = DNS_KEYS
            .iter()
            .copied()
            .find(|f| f.key() == key.get_ref().as_ref())
            .ok_or_else(|| LoadError::UnknownKey {
                line: lines.of(&key.span()),
                key: safe_key(key.get_ref()),
            })?;
        let line = lines.of(&value.span());
        seen.push((field, line));
        match field {
            Field::DnsMode => {
                let s = value
                    .get_ref()
                    .as_str()
                    .ok_or(LoadError::WrongType { line, field })?;
                input.dns.mode = Some(s.to_owned());
            }
            Field::DnsServers | Field::DnsSearchDomains => {
                let (texts, at) = string_list(value, lines, field)?;
                if field == Field::DnsServers {
                    input.dns.servers = texts;
                } else {
                    input.dns.search_domains = texts;
                }
                entry_lines.set(field, at);
            }
            _ => return Err(LoadError::UnknownKey { line, key: None }),
        }
    }
    Ok(())
}

/// Reads a Profile's `routing` table (closed keys [`ROUTING_KEYS`]) into `input.routing`.
fn decode_routing(
    value: &Spanned<DeValue<'_>>,
    lines: &Lines<'_>,
    input: &mut ProfileInput,
    seen: &mut Vec<(Field, usize)>,
    entry_lines: &mut EntryLines,
) -> Result<(), LoadError> {
    let DeValue::Table(table) = value.get_ref() else {
        return Err(LoadError::WrongType {
            line: lines.of(&value.span()),
            field: Field::Routing,
        });
    };
    for (key, value) in entries(table) {
        let field = ROUTING_KEYS
            .iter()
            .copied()
            .find(|f| f.key() == key.get_ref().as_ref())
            .ok_or_else(|| LoadError::UnknownKey {
                line: lines.of(&key.span()),
                key: safe_key(key.get_ref()),
            })?;
        let line = lines.of(&value.span());
        seen.push((field, line));
        let wrong = |line| LoadError::WrongType { line, field };
        match field {
            Field::RoutingMode => {
                let s = value.get_ref().as_str().ok_or_else(|| wrong(line))?;
                input.routing.mode = Some(s.to_owned());
            }
            Field::RoutingInclude | Field::RoutingExtra => {
                let (texts, at) = string_list(value, lines, field)?;
                if field == Field::RoutingInclude {
                    input.routing.include = texts;
                } else {
                    input.routing.extra = texts;
                }
                entry_lines.set(field, at);
            }
            _ => return Err(LoadError::UnknownKey { line, key: None }),
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct FileDoc<'a> {
    schema_version: i64,
    profile: Vec<Record<'a>>,
}

#[derive(Serialize)]
struct Record<'a> {
    id: String,
    name: &'a str,
    server_url: &'a str,
    protocol: &'a str,
    auth: &'a str,
    username: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    auth_group: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reconnect_timeout_secs: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    server_fingerprint: Option<&'a str>,
    kill_switch: bool,
    allow_lan: bool,
    routing: RoutingRecord,
    dns: DnsRecord,
}

#[derive(Serialize)]
struct DnsRecord {
    mode: &'static str,
    servers: Vec<String>,
    search_domains: Vec<String>,
}

#[derive(Serialize)]
struct RoutingRecord {
    mode: &'static str,
    include: Vec<String>,
    extra: Vec<String>,
}

/// The serialiser refused the document (no detail: its message could quote a value).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("cannot write profiles.toml")]
pub struct EncodeError;

/// Writes Profiles as `profiles.toml` text: `schema_version = 5`, then one `[[profile]]` table
/// per Profile holding only the keys of [`PROFILE_KEYS`] (`auth`, `kill_switch`, `allow_lan`,
/// a `routing` table with
/// `mode`, `include` and `extra`, and a `dns` table with `mode`, `servers` and `search_domains`
/// on every Profile).
///
/// # Errors
///
/// [`EncodeError`] when the serialiser refuses the document.
pub fn encode(profiles: &[Profile]) -> Result<String, EncodeError> {
    let doc = FileDoc {
        schema_version: SCHEMA_VERSION,
        profile: profiles
            .iter()
            .map(|p| {
                let f = p.fields();
                Record {
                    id: p.id().to_string(),
                    name: f.name().as_str(),
                    server_url: f.server_url().as_str(),
                    protocol: f.protocol().as_str(),
                    auth: f.auth().as_str(),
                    username: f.username().as_str(),
                    auth_group: f.auth_group().map(super::text::AuthGroup::as_str),
                    reconnect_timeout_secs: f
                        .options()
                        .reconnect_timeout_secs
                        .map(super::options::ReconnectTimeout::secs),
                    server_fingerprint: f
                        .server_fingerprint()
                        .map(super::options::Fingerprint::as_str),
                    kill_switch: f.kill_switch(),
                    allow_lan: f.allow_lan(),
                    routing: RoutingRecord {
                        mode: f.routing().mode().as_str(),
                        include: f
                            .routing()
                            .include()
                            .iter()
                            .map(ToString::to_string)
                            .collect(),
                        extra: f
                            .routing()
                            .extra()
                            .iter()
                            .map(ToString::to_string)
                            .collect(),
                    },
                    dns: DnsRecord {
                        mode: f.dns().mode().as_str(),
                        servers: f.dns().servers().iter().map(ToString::to_string).collect(),
                        search_domains: f
                            .dns()
                            .search_domains()
                            .iter()
                            .map(|d| d.as_str().to_owned())
                            .collect(),
                    },
                }
            })
            .collect(),
    };
    toml::to_string(&doc).map_err(|_| EncodeError)
}

#[cfg(test)]
#[path = "codec_tests.rs"]
mod tests;
