//! The Profile as a `Connect` carries it.
//!
//! [`ProfileWire`] decodes through a private raw struct with `deny_unknown_fields` and the keys
//! of `profiles.toml`: required `id`, `name`, `server_url`, `protocol`, `username`; optional
//! `auth_group`, `reconnect_timeout_secs`, `server_fingerprint` (absent or `null` = not set);
//! required `routing` (task 025), an object with exactly the required keys `mode`, `include` and
//! `extra` (`deny_unknown_fields`), validated by `Routing::parse` inside
//! [`ProfileFields::parse`]; required `dns` (task 026), an object with exactly the required keys
//! `mode`, `servers` and `search_domains` (`deny_unknown_fields`), validated by `Dns::parse`
//! inside [`ProfileFields::parse`]; required `kill_switch` and `allow_lan` (task 032), each a
//! JSON boolean; never `auth` (task 020: the Helper doesn't use it, and a frame holding it is refused as an
//! unknown field), so a decoded Profile has `auth = password`.
//! The values then go through 001's one validation path ([`ProfileId::parse`],
//! [`ProfileFields::parse`]); a refusal drops the field error, so the decode error holds no value.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::profile::{DnsInput, Profile, ProfileFields, ProfileId, ProfileInput, RoutingInput};

/// A Profile that passed 001's validation, as sent in `Connect`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawProfileWire", into = "RawProfileWire")]
pub struct ProfileWire(Profile);

impl ProfileWire {
    /// Wraps a validated Profile.
    #[must_use]
    pub const fn new(profile: Profile) -> Self {
        Self(profile)
    }

    /// The Profile.
    #[must_use]
    pub const fn profile(&self) -> &Profile {
        &self.0
    }

    /// The Profile, by value.
    #[must_use]
    pub fn into_profile(self) -> Profile {
        self.0
    }
}

impl fmt::Debug for ProfileWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfileWire {
    id: String,
    name: String,
    server_url: String,
    protocol: String,
    username: String,
    #[serde(default)]
    auth_group: Option<String>,
    #[serde(default)]
    reconnect_timeout_secs: Option<i64>,
    #[serde(default)]
    server_fingerprint: Option<String>,
    routing: RawRouting,
    dns: RawDns,
    kill_switch: bool,
    allow_lan: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRouting {
    mode: String,
    include: Vec<String>,
    extra: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDns {
    mode: String,
    servers: Vec<String>,
    search_domains: Vec<String>,
}

/// A wire Profile that failed 001's validation. Carries nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidProfile;

impl fmt::Display for InvalidProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid profile")
    }
}

impl TryFrom<RawProfileWire> for ProfileWire {
    type Error = InvalidProfile;

    fn try_from(raw: RawProfileWire) -> Result<Self, InvalidProfile> {
        let id = ProfileId::parse(&raw.id).map_err(|_| InvalidProfile)?;
        let fields = ProfileFields::parse(&ProfileInput {
            name: raw.name,
            server_url: raw.server_url,
            protocol: Some(raw.protocol),
            username: raw.username,
            auth_group: raw.auth_group,
            reconnect_timeout_secs: raw.reconnect_timeout_secs,
            server_fingerprint: raw.server_fingerprint,
            auth: None,
            routing: RoutingInput {
                mode: Some(raw.routing.mode),
                include: raw.routing.include,
                extra: raw.routing.extra,
            },
            dns: DnsInput {
                mode: Some(raw.dns.mode),
                servers: raw.dns.servers,
                search_domains: raw.dns.search_domains,
            },
            kill_switch: raw.kill_switch,
            allow_lan: raw.allow_lan,
        })
        .map_err(|_| InvalidProfile)?;
        Ok(Self(Profile::new(id, fields)))
    }
}

impl From<ProfileWire> for RawProfileWire {
    fn from(p: ProfileWire) -> Self {
        let input = p.0.fields().to_input();
        Self {
            id: p.0.id().to_string(),
            name: input.name,
            server_url: input.server_url,
            protocol: input
                .protocol
                .unwrap_or_else(|| p.0.fields().protocol().as_str().to_owned()),
            username: input.username,
            auth_group: input.auth_group,
            reconnect_timeout_secs: input.reconnect_timeout_secs,
            server_fingerprint: input.server_fingerprint,
            routing: RawRouting {
                mode: p.0.fields().routing().mode().as_str().to_owned(),
                include: input.routing.include,
                extra: input.routing.extra,
            },
            dns: RawDns {
                mode: p.0.fields().dns().mode().as_str().to_owned(),
                servers: input.dns.servers,
                search_domains: input.dns.search_domains,
            },
            kill_switch: input.kill_switch,
            allow_lan: input.allow_lan,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T7 (task 020, D5): `auth` is never on the wire; a wire Profile holding it is refused, and
    /// a decoded Profile has `auth = password`.
    #[test]
    fn auth_is_not_on_the_wire() {
        let fields = ProfileFields::parse(&ProfileInput {
            name: "Work".into(),
            server_url: "vpn.example.com".into(),
            username: "u".into(),
            auth: Some("sso".into()),
            ..ProfileInput::default()
        })
        .unwrap();
        let wire = ProfileWire::new(Profile::new(ProfileId::new_v4(), fields));
        let json = serde_json::to_value(&wire).unwrap();
        assert!(json.get("auth").is_none(), "{json}");
        let back: ProfileWire = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(
            back.profile().fields().auth(),
            crate::profile::Auth::Password
        );
        let mut with_auth = json;
        with_auth["auth"] = serde_json::Value::from("sso");
        assert!(serde_json::from_value::<ProfileWire>(with_auth).is_err());
    }

    /// T14 (task 032): `kill_switch` and `allow_lan` are required JSON booleans on the wire.
    #[test]
    fn kill_switch_fields_on_the_wire() {
        let fields = ProfileFields::parse(&ProfileInput {
            name: "Work".into(),
            server_url: "vpn.example.com".into(),
            username: "u".into(),
            kill_switch: true,
            allow_lan: true,
            ..ProfileInput::default()
        })
        .unwrap();
        let wire = ProfileWire::new(Profile::new(ProfileId::new_v4(), fields));
        let json = serde_json::to_value(&wire).unwrap();
        assert_eq!(json["kill_switch"], serde_json::Value::Bool(true));
        assert_eq!(json["allow_lan"], serde_json::Value::Bool(true));
        let back: ProfileWire = serde_json::from_value(json.clone()).unwrap();
        assert!(back.profile().fields().kill_switch());
        assert!(back.profile().fields().allow_lan());
        for key in ["kill_switch", "allow_lan"] {
            let mut missing = json.clone();
            missing.as_object_mut().unwrap().remove(key);
            assert!(
                serde_json::from_value::<ProfileWire>(missing).is_err(),
                "{key} missing"
            );
            for bad in [
                serde_json::json!("true"),
                serde_json::json!(1),
                serde_json::Value::Null,
            ] {
                let mut v = json.clone();
                v[key] = bad.clone();
                assert!(
                    serde_json::from_value::<ProfileWire>(v).is_err(),
                    "{key} = {bad}"
                );
            }
        }
    }
}
