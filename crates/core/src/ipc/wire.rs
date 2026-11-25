//! The Profile as a `Connect` carries it.
//!
//! [`ProfileWire`] decodes through a private raw struct with `deny_unknown_fields` and the keys
//! of `profiles.toml`: required `id`, `name`, `server_url`, `protocol`, `username`; optional
//! `auth_group`, `reconnect_timeout_secs`, `server_fingerprint` (absent or `null` = not set).
//! The values then go through 001's one validation path ([`ProfileId::parse`],
//! [`ProfileFields::parse`]); a refusal drops the field error, so the decode error holds no value.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::profile::{Profile, ProfileFields, ProfileId, ProfileInput};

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
        }
    }
}
