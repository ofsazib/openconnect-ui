//! Shared `Connect` fixtures for the ipc tests.

use serde_json::{Value, json};

use super::{ProfileWire, Request, Secret, WirePassword};
use crate::profile::{Profile, ProfileFields, ProfileId, ProfileInput};

pub const ID: &str = "3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f";

/// A valid wire Profile as JSON (every optional key set).
pub fn profile_json() -> Value {
    json!({
        "id": ID,
        "name": "Work",
        "server_url": "https://vpn.example.com",
        "protocol": "anyconnect",
        "username": "alice",
        "auth_group": "Staff",
        "reconnect_timeout_secs": 60,
        "server_fingerprint": null,
        "routing": {"mode": "server", "include": [], "extra": []},
        "dns": {"mode": "server", "servers": [], "search_domains": []},
        "kill_switch": false,
        "allow_lan": false
    })
}

/// A valid `Connect` body as JSON, `type` first.
pub fn connect_json(profile: &Value, secret: &Value) -> String {
    format!(r#"{{"type":"Connect","profile":{profile},"secret":{secret}}}"#)
}

pub fn profile() -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "https://vpn.example.com".into(),
        protocol: Some("anyconnect".into()),
        username: "alice".into(),
        auth_group: Some("Staff".into()),
        reconnect_timeout_secs: Some(60),
        server_fingerprint: None,
        auth: None,
        routing: crate::profile::RoutingInput::default(),
        dns: crate::profile::DnsInput::default(),
        allow_lan: false,
        kill_switch: false,
    })
    .unwrap();
    Profile::new(ProfileId::parse(ID).unwrap(), fields)
}

pub fn password(p: &str) -> Secret {
    Secret::Password(WirePassword::parse(p.into()).unwrap())
}

/// A valid `ProbeFingerprint` (task 013).
pub fn probe_request() -> Request {
    Request::ProbeFingerprint {
        profile: ProfileWire::new(profile()),
    }
}

/// A valid `ProbeFingerprint` body as JSON, `type` first.
pub fn probe_json(profile: &Value) -> String {
    format!(r#"{{"type":"ProbeFingerprint","profile":{profile}}}"#)
}

pub fn connect_request(p: &str) -> Request {
    Request::Connect {
        profile: ProfileWire::new(profile()),
        secret: password(p),
    }
}
