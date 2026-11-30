//! The state file `killswitch.toml` (Guard 2): [`encode`] writes a [`StateRecord`]; [`decode`]
//! accepts exactly the nine keys below and returns [`Tampered`] for every other input.
//!
//! Keys (closed list, each required): `schema_version = 1`, `active = true`, `profile_id`,
//! `host`, `gateways`, `port`, `allow_lan`, `token` (1–20 digits, a string: pf tokens exceed
//! `i64::MAX`), `boot_id` (the `kern.bootsessionuuid` the token was taken in, or empty). A
//! record is either full (a Profile id, a host of the server-URL grammar, 1–16 gateways, port
//! 1–65535) or safe (`profile_id = ""`, `host = ""`, `gateways = []`, `port = 0`,
//! `allow_lan = false`); any mix of the two is tampered.

use std::fmt;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use super::MAX_STATE_BYTES;
use super::addr::{ArmHost, GatewaySet};
use super::pf::Token;
use crate::profile::ProfileId;

const SCHEMA_VERSION: i64 = 1;

/// A boot's session UUID (`kern.bootsessionuuid`), canonical 8-4-4-4-12 hex text.
#[derive(Clone, PartialEq, Eq)]
pub struct BootId(String);

impl BootId {
    /// Exactly 36 bytes: hex digits (either case) with `-` at positions 8, 13, 18 and 23.
    /// Stored lower-case. `None` for every other text.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let b = text.as_bytes();
        if b.len() != 36 {
            return None;
        }
        let ok = b.iter().enumerate().all(|(i, &c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_hexdigit(),
        });
        ok.then(|| Self(text.to_ascii_lowercase()))
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for BootId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BootId(..)")
    }
}

/// What the state file records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateRecord {
    /// The Profile; `None` in a safe record.
    pub profile_id: Option<ProfileId>,
    /// The server host; `None` in a safe record.
    pub host: Option<ArmHost>,
    /// The gateways; `None` = a safe record.
    pub gateways: Option<GatewaySet>,
    /// The Profile's port; 0 in a safe record.
    pub port: u16,
    /// Whether local subnets pass; false in a safe record.
    pub allow_lan: bool,
    /// The pf reference token taken with these rules.
    pub token: Token,
    /// The boot the token was taken in; `None` when it could not be read.
    pub boot_id: Option<BootId>,
}

impl StateRecord {
    /// A safe record holding `token`.
    #[must_use]
    pub const fn safe(token: Token, boot_id: Option<BootId>) -> Self {
        Self {
            profile_id: None,
            host: None,
            gateways: None,
            port: 0,
            allow_lan: false,
            token,
            boot_id,
        }
    }
}

/// The state file was not exactly a record [`encode`] writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("kill-switch state file refused")]
pub struct Tampered;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    schema_version: i64,
    active: bool,
    profile_id: String,
    host: String,
    gateways: Vec<String>,
    port: i64,
    allow_lan: bool,
    token: String,
    boot_id: String,
}

/// The file text for `record`.
#[must_use]
pub fn encode(record: &StateRecord) -> String {
    let raw = Raw {
        schema_version: SCHEMA_VERSION,
        active: true,
        profile_id: record
            .profile_id
            .map_or_else(String::new, |p| p.to_string()),
        host: record
            .host
            .as_ref()
            .map_or_else(String::new, ArmHost::to_text),
        gateways: record.gateways.as_ref().map_or_else(Vec::new, |g| {
            g.as_slice().iter().map(|g| g.addr().to_string()).collect()
        }),
        port: i64::from(record.port),
        allow_lan: record.allow_lan,
        token: record.token.get().to_string(),
        boot_id: record
            .boot_id
            .as_ref()
            .map_or_else(String::new, |b| b.as_str().to_owned()),
    };
    toml::to_string(&raw).unwrap_or_default()
}

/// Parses the file's bytes (see the module docs).
///
/// # Errors
/// [`Tampered`] for every input but a well-formed full or safe record.
pub fn decode(bytes: &[u8]) -> Result<StateRecord, Tampered> {
    if bytes.len() > MAX_STATE_BYTES {
        return Err(Tampered);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Tampered)?;
    let raw: Raw = toml::from_str(text).map_err(|_| Tampered)?;
    if raw.schema_version != SCHEMA_VERSION || !raw.active {
        return Err(Tampered);
    }
    let token = Token::parse_decimal(&raw.token).map_err(|_| Tampered)?;
    let boot_id = if raw.boot_id.is_empty() {
        None
    } else {
        Some(BootId::parse(&raw.boot_id).ok_or(Tampered)?)
    };
    let safe = raw.profile_id.is_empty()
        && raw.host.is_empty()
        && raw.gateways.is_empty()
        && raw.port == 0
        && !raw.allow_lan;
    if safe {
        return Ok(StateRecord::safe(token, boot_id));
    }
    let profile_id = ProfileId::parse(&raw.profile_id).map_err(|_| Tampered)?;
    let host = ArmHost::parse(&raw.host).ok_or(Tampered)?;
    let addrs = raw
        .gateways
        .iter()
        .map(|g| g.parse::<IpAddr>().map_err(|_| Tampered))
        .collect::<Result<Vec<_>, _>>()?;
    let gateways = GatewaySet::from_stored(&addrs).map_err(|_| Tampered)?;
    let port = u16::try_from(raw.port)
        .ok()
        .filter(|p| *p != 0)
        .ok_or(Tampered)?;
    Ok(StateRecord {
        profile_id: Some(profile_id),
        host: Some(host),
        gateways: Some(gateways),
        port,
        allow_lan: raw.allow_lan,
        token,
        boot_id,
    })
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use std::fmt::Write as _;

    use proptest::prelude::*;

    use super::{BootId, StateRecord, Tampered, decode, encode};
    use crate::killswitch::addr::{ArmHost, GatewaySet};
    use crate::killswitch::pf::Token;
    use crate::profile::ProfileId;

    const UUID: &str = "0d4a3c4e-8b1f-4c2a-9e3d-5f6a7b8c9d0e";
    const PID: &str = "6f1c2d3e-4a5b-4c6d-8e7f-0a1b2c3d4e5f";

    fn full() -> StateRecord {
        StateRecord {
            profile_id: Some(ProfileId::parse(PID).unwrap()),
            host: Some(ArmHost::Name("vpn.example.com".into())),
            gateways: Some(
                GatewaySet::from_resolved(
                    ["203.0.113.7", "2001:db8::7"].map(|a| a.parse::<IpAddr>().unwrap()),
                )
                .unwrap(),
            ),
            port: 443,
            allow_lan: true,
            token: Token::for_tests(u64::MAX),
            boot_id: BootId::parse(UUID),
        }
    }

    /// T7b: `BootId::parse` rows.
    #[test]
    fn boot_id_parse() {
        assert_eq!(BootId::parse(UUID).unwrap().as_str(), UUID);
        assert_eq!(BootId::parse(&UUID.to_uppercase()).unwrap().as_str(), UUID);
        for bad in [
            String::new(),
            "abc".into(),
            UUID[..35].to_owned(),
            format!("{UUID}0"),
            UUID.replace('-', ""),
            "0d4a3c4e8-b1f-4c2a-9e3d-5f6a7b8c9d0e".into(),
            UUID.replacen('0', "g", 1),
            format!(" {}", &UUID[1..]),
            format!("{} ", &UUID[..35]),
            format!("{UUID}\n{UUID}"),
            format!("{UUID}x"),
        ] {
            assert!(BootId::parse(&bad).is_none(), "{bad:?}");
        }
    }

    /// T8: round trip of a full and a safe record.
    #[test]
    fn round_trip() {
        let f = full();
        assert_eq!(decode(encode(&f).as_bytes()), Ok(f));
        let s = StateRecord::safe(Token::for_tests(5), None);
        assert_eq!(decode(encode(&s).as_bytes()), Ok(s));
        let ip = StateRecord {
            host: Some(ArmHost::Ip("2001:db8::7".parse().unwrap())),
            ..full()
        };
        assert_eq!(decode(encode(&ip).as_bytes()), Ok(ip));
    }

    proptest! {
        #[test]
        fn proptest_state_round_trip(
            token in any::<u64>(),
            port in 1u16..,
            allow_lan in any::<bool>(),
            octets in proptest::collection::vec(1u8..=223, 1..=16),
            with_boot in any::<bool>(),
        ) {
            let addrs: Vec<IpAddr> = octets.iter().enumerate()
                .map(|(i, o)| IpAddr::from([10, *o, u8::try_from(i).unwrap(), 1]))
                .collect();
            let r = StateRecord {
                gateways: Some(GatewaySet::from_resolved(addrs).unwrap()),
                port,
                allow_lan,
                token: Token::for_tests(token),
                boot_id: if with_boot { BootId::parse(UUID) } else { None },
                ..full()
            };
            prop_assert_eq!(decode(encode(&r).as_bytes()), Ok(r));
        }
    }

    fn file(edit: &[(&str, &str)], drop: &[&str], extra: &str) -> String {
        let mut keys: Vec<(&str, String)> = vec![
            ("schema_version", "1".into()),
            ("active", "true".into()),
            ("profile_id", format!("\"{PID}\"")),
            ("host", "\"vpn.example.com\"".into()),
            ("gateways", "[\"203.0.113.7\"]".into()),
            ("port", "443".into()),
            ("allow_lan", "false".into()),
            ("token", "\"123\"".into()),
            ("boot_id", format!("\"{UUID}\"")),
        ];
        for (k, v) in edit {
            keys.iter_mut().find(|(n, _)| n == k).unwrap().1 = (*v).to_owned();
        }
        keys.retain(|(k, _)| !drop.contains(k));
        let mut out = keys.iter().fold(String::new(), |mut acc, (k, v)| {
            let _ = writeln!(acc, "{k} = {v}");
            acc
        });
        out.push_str(extra);
        out
    }

    /// T9: every refused shape → `Tampered`.
    #[test]
    fn refused_shapes() {
        assert!(decode(file(&[], &[], "").as_bytes()).is_ok());
        let safe = file(
            &[
                ("profile_id", "\"\""),
                ("host", "\"\""),
                ("gateways", "[]"),
                ("port", "0"),
            ],
            &[],
            "",
        );
        assert!(decode(safe.as_bytes()).is_ok());
        let seventeen = format!(
            "[{}]",
            (1..=17)
                .map(|i| format!("\"10.0.0.{i}\""))
                .collect::<Vec<_>>()
                .join(",")
        );
        let mut rows: Vec<String> = vec![
            file(&[], &[], "x = 1\n"),
            file(&[], &[], "kill = true\n"),
            file(&[("active", "false")], &[], ""),
            file(&[("schema_version", "2")], &[], ""),
            file(&[("token", "5")], &[], ""),
            file(&[("token", "\"1a\"")], &[], ""),
            file(&[("token", "\"\"")], &[], ""),
            file(&[("token", "\"18446744073709551616\"")], &[], ""),
            file(&[("gateways", "[]")], &[], ""),
            file(&[("gateways", &seventeen)], &[], ""),
            file(&[("gateways", "[\"0.0.0.0\"]")], &[], ""),
            file(&[("gateways", "[\"10.0.0.1\", \"10.0.0.1\"]")], &[], ""),
            file(&[("gateways", "[\"pass all\"]")], &[], ""),
            file(&[("port", "0")], &[], ""),
            file(&[("port", "65536")], &[], ""),
            file(&[("port", "-1")], &[], ""),
            file(&[("host", "\"a;b\"")], &[], ""),
            file(&[("host", "\"pass all\"")], &[], ""),
            file(&[("host", "\"\"")], &[], ""),
            file(&[("profile_id", "\"\"")], &[], ""),
            file(&[("profile_id", "\"not-a-uuid\"")], &[], ""),
            file(&[("boot_id", "\"not-a-uuid\"")], &[], ""),
            file(
                &[
                    ("profile_id", "\"\""),
                    ("host", "\"\""),
                    ("gateways", "[]"),
                    ("port", "443"),
                ],
                &[],
                "",
            ),
            file(
                &[("profile_id", "\"\""), ("gateways", "[]"), ("port", "0")],
                &[],
                "",
            ),
            file(
                &[
                    ("profile_id", "\"\""),
                    ("host", "\"\""),
                    ("gateways", "[]"),
                    ("port", "0"),
                    ("allow_lan", "true"),
                ],
                &[],
                "",
            ),
            file(&[], &[], "active = true\n"),
            "a".repeat(4097),
        ];
        for k in [
            "schema_version",
            "active",
            "profile_id",
            "host",
            "gateways",
            "port",
            "allow_lan",
            "token",
            "boot_id",
        ] {
            rows.push(file(&[], &[k], ""));
        }
        for row in &rows {
            assert_eq!(decode(row.as_bytes()), Err(Tampered), "{row}");
        }
        assert_eq!(decode(&[0xff, 0xfe, b'\n']), Err(Tampered));
        let mut big = file(&[], &[], "");
        big.push_str(&"#".repeat(4096 - big.len()));
        assert_eq!(big.len(), 4096);
        assert!(decode(big.as_bytes()).is_ok());
        big.push('#');
        assert_eq!(decode(big.as_bytes()), Err(Tampered));
    }
}
