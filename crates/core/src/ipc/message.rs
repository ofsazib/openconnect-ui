//! The messages of the protocol and their decoders.
//!
//! Every variant of [`Request`] and [`Reply`] is a struct variant (a field-less command is written
//! `Ping {}`). [`Reply`] decodes through serde's internally-tagged derive, which applies
//! `deny_unknown_fields` to struct variants but not to unit variants. [`Request`] decodes through
//! [`decode_request`]'s hand-written seed: first key `type`, then one `deny_unknown_fields` body
//! struct per command, read straight from the input.

use std::fmt;
use std::str::FromStr;

use serde::de::value::MapAccessDeserializer;
use serde::de::{self, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Serialize};

use super::IpcError;
use super::otp::{OtpCode, OtpLabel};
use super::secret::Secret;
use super::tunnel::{ProbeFailure, SuspendHow, Teardown, TunnelError, TunnelState};
use super::wire::ProfileWire;
use crate::credentials::SessionCookie;
use crate::killswitch::KillSwitchStatus;
use crate::profile::{Fingerprint, ProfileId};

/// The `type` names of [`Request`], used to tell an unknown command from a malformed frame.
pub const KNOWN_REQUESTS: [&str; 11] = [
    "Hello",
    "Ping",
    "Connect",
    "Disconnect",
    "Status",
    "Subscribe",
    "ProbeFingerprint",
    "Suspend",
    "Kick",
    "ProvideOtp",
    "KillSwitchOff",
];

/// A message from the Agent to the Helper. `Serialize` writes `type` first; decoding is
/// [`decode_request`].
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type")]
pub enum Request {
    /// The first message of a connection.
    Hello {
        /// The protocol version the Agent speaks.
        protocol_version: u32,
    },
    /// Asks the Helper for its version.
    Ping {},
    /// Starts a Tunnel for `profile`, giving openconnect `secret` on stdin.
    Connect {
        /// The Profile, validated by 001's rules.
        profile: ProfileWire,
        /// The secret openconnect reads on stdin.
        secret: Secret,
    },
    /// Tears the running Tunnel down.
    Disconnect {},
    /// Asks for the Tunnel's state.
    Status {},
    /// Turns the connection into a stream of `StateChanged`, `CookieIssued` (task 008) and
    /// `OtpRequested` (task 018) events.
    Subscribe {},
    /// Runs openconnect for `profile` with no secret and the never-matching `--servercert` and
    /// replies with the Server fingerprint it printed (task 013). Has no secret field.
    ProbeFingerprint {
        /// The Profile, validated by 001's rules.
        profile: ProfileWire,
    },
    /// Before sleep (task 014): ends openconnect with SIGHUP (the gateway session stays valid),
    /// with SIGTERM → SIGKILL as the fallback; the Tunnel becomes `Suspended`.
    Suspend {},
    /// After a network change (task 014): SIGUSR2 to openconnect (reconnect now, same process).
    Kick {},
    /// Answers the gateway's one-time code prompt (task 018); accepted only while the Tunnel is
    /// `AwaitingOtp`.
    ProvideOtp {
        /// The code openconnect reads on stdin.
        code: OtpCode,
    },
    /// The kill switch's escape hatch (task 032): flush the pf anchor, release the Helper's pf
    /// token and delete the state file. Has no fields.
    KillSwitchOff {},
}

/// A message from the Helper to the Agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Reply {
    /// Accepts a `Hello`.
    Hello {
        /// The protocol version the Helper speaks.
        protocol_version: u32,
    },
    /// Answers a `Ping`.
    Pong {
        /// The Helper's version.
        helper_version: Version,
    },
    /// Answers a `Connect`: openconnect was started for this Profile.
    Connecting {
        /// The Profile.
        profile_id: ProfileId,
    },
    /// Answers a `Disconnect`: the Tunnel's child exited.
    Disconnected {
        /// Which signal ended the teardown.
        how: Teardown,
    },
    /// Answers a `Status`.
    Status {
        /// The Tunnel's state.
        state: TunnelState,
        /// The kill switch (task 032).
        kill_switch: KillSwitchStatus,
    },
    /// An event of a `Subscribe` stream: the current state (first), then each change.
    StateChanged {
        /// The Tunnel's state.
        state: TunnelState,
    },
    /// An event of a `Subscribe` stream (task 008): openconnect printed this Session cookie for
    /// the running Profile. The only reply that carries a secret.
    CookieIssued {
        /// The Profile the Tunnel runs.
        profile_id: ProfileId,
        /// The cookie.
        cookie: SessionCookie,
    },
    /// Answers a `ProbeFingerprint`: the pin the server presented (task 013), validated by 001's
    /// rule on decode.
    Fingerprint {
        /// The server's pin.
        pin: Fingerprint,
    },
    /// Answers a `ProbeFingerprint`: no pin was read (task 013).
    ProbeFailed {
        /// Why.
        reason: ProbeFailure,
    },
    /// Answers a `Suspend` (task 014): the child exited after this signal; the Tunnel is
    /// `Suspended`.
    Suspended {
        /// Which signal ended it.
        how: SuspendHow,
    },
    /// Answers a `Kick` (task 014): SIGUSR2 was sent to the child.
    Kicked {},
    /// An event of a `Subscribe` stream (task 018): openconnect asks for a one-time code for
    /// the running Profile; the Tunnel is `AwaitingOtp`. `label` is the field's filtered text.
    OtpRequested {
        /// The Profile the Tunnel runs.
        profile_id: ProfileId,
        /// The prompt's label.
        label: OtpLabel,
    },
    /// Answers a `KillSwitchOff` (task 032): the anchor is flushed and the state file gone.
    KillSwitchCleared {},
    /// An event of a `Subscribe` stream (task 032): the kill switch, right after the first
    /// `StateChanged` and on each change.
    KillSwitchChanged {
        /// The kill switch.
        kill_switch: KillSwitchStatus,
    },
    /// Refuses a Tunnel command; the connection stays open.
    Refused {
        /// Why.
        error: TunnelError,
    },
    /// Refuses the last message; the Helper closes the connection after it.
    Error {
        /// Why.
        code: IpcError,
    },
}

/// A `major.minor.patch` version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    /// Major part.
    pub major: u32,
    /// Minor part.
    pub minor: u32,
    /// Patch part.
    pub patch: u32,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A version string that is not exactly three dot-separated `u32` numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a version is three dot-separated numbers")]
pub struct BadVersion;

impl FromStr for Version {
    type Err = BadVersion;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut parts = s.split('.').map(|p| {
            if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) {
                p.parse::<u32>().map_err(|_| BadVersion)
            } else {
                Err(BadVersion)
            }
        });
        let (Some(major), Some(minor), Some(patch), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(BadVersion);
        };
        Ok(Version {
            major: major?,
            minor: minor?,
            patch: patch?,
        })
    }
}

/// Decodes a request body.
///
/// Closed classification: a body that parses as a [`Request`] is that request; a JSON object
/// whose first key is `type` with a string value outside [`KNOWN_REQUESTS`] (and whose other
/// values are well-formed JSON) is [`IpcError::UnknownCommand`]; every other body (including
/// `type` not first, a duplicate key, an unknown field) is [`IpcError::Malformed`]. The peer's
/// text is never copied into the error. Decoding reads each value straight from `body` into its
/// typed field: it builds no `serde_json::Value` and no serde `Content` buffer.
///
/// # Errors
/// [`IpcError::UnknownCommand`] or [`IpcError::Malformed`] as above.
pub fn decode_request(body: &[u8]) -> Result<Request, IpcError> {
    let mut de = serde_json::Deserializer::from_slice(body);
    let decoded = RequestSeed
        .deserialize(&mut de)
        .and_then(|r| de.end().map(|()| r));
    match decoded {
        Ok(Some(request)) => Ok(request),
        Ok(None) => Err(IpcError::UnknownCommand),
        Err(_) => Err(IpcError::Malformed),
    }
}

/// The request kinds (closed list, one per [`KNOWN_REQUESTS`] name).
#[derive(Clone, Copy)]
enum Kind {
    Hello,
    Ping,
    Connect,
    Disconnect,
    Status,
    Subscribe,
    ProbeFingerprint,
    Suspend,
    Kick,
    ProvideOtp,
    KillSwitchOff,
}

impl Kind {
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "Hello" => Some(Self::Hello),
            "Ping" => Some(Self::Ping),
            "Connect" => Some(Self::Connect),
            "Disconnect" => Some(Self::Disconnect),
            "Status" => Some(Self::Status),
            "Subscribe" => Some(Self::Subscribe),
            "ProbeFingerprint" => Some(Self::ProbeFingerprint),
            "Suspend" => Some(Self::Suspend),
            "Kick" => Some(Self::Kick),
            "ProvideOtp" => Some(Self::ProvideOtp),
            "KillSwitchOff" => Some(Self::KillSwitchOff),
            _ => None,
        }
    }
}

/// The first key: accepted only when it is `type`.
struct TypeKey;

impl<'de> Deserialize<'de> for TypeKey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = TypeKey;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("the key `type`")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<TypeKey, E> {
                if v == "type" {
                    Ok(TypeKey)
                } else {
                    Err(E::custom("first key is not `type`"))
                }
            }
        }
        d.deserialize_str(V)
    }
}

/// The `type` value: `Some(kind)` for a known name, `None` for any other string.
struct TypeName(Option<Kind>);

impl<'de> Deserialize<'de> for TypeName {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = TypeName;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a command name")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<TypeName, E> {
                Ok(TypeName(Kind::from_name(v)))
            }
        }
        d.deserialize_str(V)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HelloBody {
    protocol_version: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyBody {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectBody {
    profile: ProfileWire,
    secret: Secret,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbeBody {
    profile: ProfileWire,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProvideOtpBody {
    code: OtpCode,
}

/// Decodes one request object: `Ok(None)` = a well-formed object naming an unknown command.
struct RequestSeed;

impl<'de> DeserializeSeed<'de> for RequestSeed {
    type Value = Option<Request>;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for RequestSeed {
    type Value = Option<Request>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a request object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        if map.next_key::<TypeKey>()?.is_none() {
            return Err(de::Error::custom("no `type`"));
        }
        let TypeName(kind) = map.next_value()?;
        let Some(kind) = kind else {
            while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            return Ok(None);
        };
        let body = MapAccessDeserializer::new(map);
        Ok(Some(match kind {
            Kind::Hello => {
                let HelloBody { protocol_version } = HelloBody::deserialize(body)?;
                Request::Hello { protocol_version }
            }
            Kind::Ping => {
                EmptyBody::deserialize(body)?;
                Request::Ping {}
            }
            Kind::Connect => {
                let ConnectBody { profile, secret } = ConnectBody::deserialize(body)?;
                Request::Connect { profile, secret }
            }
            Kind::Disconnect => {
                EmptyBody::deserialize(body)?;
                Request::Disconnect {}
            }
            Kind::Status => {
                EmptyBody::deserialize(body)?;
                Request::Status {}
            }
            Kind::Subscribe => {
                EmptyBody::deserialize(body)?;
                Request::Subscribe {}
            }
            Kind::ProbeFingerprint => {
                let ProbeBody { profile } = ProbeBody::deserialize(body)?;
                Request::ProbeFingerprint { profile }
            }
            Kind::Suspend => {
                EmptyBody::deserialize(body)?;
                Request::Suspend {}
            }
            Kind::Kick => {
                EmptyBody::deserialize(body)?;
                Request::Kick {}
            }
            Kind::ProvideOtp => {
                let ProvideOtpBody { code } = ProvideOtpBody::deserialize(body)?;
                Request::ProvideOtp { code }
            }
            Kind::KillSwitchOff => {
                EmptyBody::deserialize(body)?;
                Request::KillSwitchOff {}
            }
        }))
    }
}

/// Decodes a reply body.
///
/// # Errors
/// [`IpcError::Malformed`] for anything that is not exactly one [`Reply`].
pub fn decode_reply(body: &[u8]) -> Result<Reply, IpcError> {
    serde_json::from_slice::<Reply>(body).map_err(|_| IpcError::Malformed)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::ipc::encode;

    fn body(frame: &[u8]) -> &[u8] {
        &frame[4..]
    }

    #[test]
    fn decode_request_classifies_each_shape() {
        let ok: [(&[u8], Request); 5] = [
            (br#"{"type":"Subscribe"}"#, Request::Subscribe {}),
            (br#"{"type":"Ping"}"#, Request::Ping {}),
            (
                br#"{"type":"Hello","protocol_version":1}"#,
                Request::Hello {
                    protocol_version: 1,
                },
            ),
            (br#"{"type":"Disconnect"}"#, Request::Disconnect {}),
            (br#"{"type":"Status"}"#, Request::Status {}),
        ];
        for (input, want) in ok {
            assert_eq!(
                decode_request(input),
                Ok(want),
                "{}",
                String::from_utf8_lossy(input)
            );
        }
        let malformed: [&[u8]; 26] = [
            br#"{"type":"Subscribe","x":1}"#,
            br#"{"type":"Subscribe","type":"Subscribe"}"#,
            br#"{"type":"Subscribe","protocol_version":2}"#,
            br#"{"type":"Connect"}"#,
            br#"{"x":1,"type":"Ping"}"#,
            br#"{"x":1,"type":"Exec"}"#,
            b"\xff\xfe",
            b"not json",
            b"[]",
            br#"["Connect"]"#,
            b"null",
            br#""Ping""#,
            b"{}",
            br#"{"type":1}"#,
            br#"{"type":"Pi"#,
            br#"{"type":"Ping","x":1}"#,
            br#"{"type":"Ping","protocol_version":1}"#,
            br#"{"type":"Hello","protocol_version":1,"x":1}"#,
            br#"{"type":"Hello","protocol_version":1,"protocol_version":2}"#,
            br#"{"type":"Ping","type":"Hello"}"#,
            br#"{"type":"Hello"}"#,
            br#"{"type":"Hello","protocol_version":-1}"#,
            br#"{"type":"Hello","protocol_version":1.5}"#,
            br#"{"type":"Hello","protocol_version":"1"}"#,
            br#"{"type":"Hello","protocol_version":4294967296}"#,
            br#"{"type":"Ping"} {"type":"Ping"}"#,
        ];
        for input in malformed {
            assert_eq!(
                decode_request(input),
                Err(IpcError::Malformed),
                "{}",
                String::from_utf8_lossy(input)
            );
        }
        let unknown: [&[u8]; 8] = [
            br#"{"type":"subscribe"}"#,
            br#"{"type":"SubscribeAll"}"#,
            br#"{"type":"StateChanged"}"#,
            br#"{"type":"Exec"}"#,
            br#"{"type":"connect"}"#,
            br#"{"type":"ping"}"#,
            br#"{"type":"TestOnlyCommandXyz"}"#,
            br#"{"type":"TestOnlyCommandXyz","arg":"/bin/sh"}"#,
        ];
        for input in unknown {
            assert_eq!(
                decode_request(input),
                Err(IpcError::UnknownCommand),
                "{}",
                String::from_utf8_lossy(input)
            );
        }
    }

    /// Task 014 AC8 / §8b G1a: `Suspend` and `Kick` decode only bare; every extra key (the
    /// hostile `pid`, `signal`, `target`, and a key defined here) is `Malformed`; the wire
    /// shapes of the new requests and replies.
    #[test]
    fn suspend_and_kick_refuse_every_extra_field() {
        assert_eq!(KNOWN_REQUESTS.len(), 11);
        assert_eq!(
            decode_request(br#"{"type":"Suspend"}"#),
            Ok(Request::Suspend {})
        );
        assert_eq!(decode_request(br#"{"type":"Kick"}"#), Ok(Request::Kick {}));
        for name in ["Suspend", "Kick"] {
            for extra in [
                r#""pid":1"#,
                r#""signal":"KILL""#,
                r#""target":"/bin/sh""#,
                r#""x_test_only_014":null"#,
                r#""type":"Kick""#,
                r#""profile_id":"3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f""#,
            ] {
                let input = format!(r#"{{"type":"{name}",{extra}}}"#);
                assert_eq!(
                    decode_request(input.as_bytes()),
                    Err(IpcError::Malformed),
                    "{input}"
                );
            }
            let wrong_order = format!(r#"{{"pid":1,"type":"{name}"}}"#);
            assert_eq!(
                decode_request(wrong_order.as_bytes()),
                Err(IpcError::Malformed)
            );
        }
        for lookalike in [r#"{"type":"suspend"}"#, r#"{"type":"KickAll"}"#] {
            assert_eq!(
                decode_request(lookalike.as_bytes()),
                Err(IpcError::UnknownCommand),
                "{lookalike}"
            );
        }
        let shapes: [(Vec<u8>, &[u8]); 7] = [
            (
                encode(&Request::Suspend {}).unwrap(),
                br#"{"type":"Suspend"}"#,
            ),
            (encode(&Request::Kick {}).unwrap(), br#"{"type":"Kick"}"#),
            (
                encode(&Reply::Suspended {
                    how: SuspendHow::Hangup,
                })
                .unwrap(),
                br#"{"type":"Suspended","how":"Hangup"}"#,
            ),
            (
                encode(&Reply::Suspended {
                    how: SuspendHow::Terminated,
                })
                .unwrap(),
                br#"{"type":"Suspended","how":"Terminated"}"#,
            ),
            (
                encode(&Reply::Suspended {
                    how: SuspendHow::Killed,
                })
                .unwrap(),
                br#"{"type":"Suspended","how":"Killed"}"#,
            ),
            (encode(&Reply::Kicked {}).unwrap(), br#"{"type":"Kicked"}"#),
            (
                encode(&Reply::Refused {
                    error: TunnelError::Busy,
                })
                .unwrap(),
                br#"{"type":"Refused","error":"Busy"}"#,
            ),
        ];
        for (frame, want) in shapes {
            assert_eq!(body(&frame), want, "{}", String::from_utf8_lossy(want));
        }
        let id = ProfileId::parse("3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f").unwrap();
        let state = Reply::StateChanged {
            state: TunnelState::Suspended {
                profile_id: id,
                at: 7,
            },
        };
        assert_eq!(
            body(&encode(&state).unwrap()),
            br#"{"type":"StateChanged","state":{"kind":"Suspended","profile_id":"3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f","at":7}}"#
        );
        for bad in [
            &br#"{"type":"Suspended","how":"Hangup","x":1}"#[..],
            br#"{"type":"Suspended","how":"Clean"}"#,
            br#"{"type":"Kicked","pid":1}"#,
        ] {
            assert_eq!(decode_reply(bad), Err(IpcError::Malformed));
        }
    }

    #[test]
    fn error_reply_carries_no_peer_text() {
        let code = decode_request(br#"{"type":"SECRET-MARKER-123"}"#).unwrap_err();
        let frame = encode(&Reply::Error { code }).unwrap();
        assert_eq!(body(&frame), br#"{"type":"Error","code":"UnknownCommand"}"#);
        assert!(!String::from_utf8_lossy(&frame).contains("SECRET-MARKER-123"));
    }

    #[test]
    fn requests_and_replies_have_their_documented_wire_shape() {
        let cases: [(Vec<u8>, &[u8]); 5] = [
            (
                encode(&Request::Hello {
                    protocol_version: 1,
                })
                .unwrap(),
                br#"{"type":"Hello","protocol_version":1}"#,
            ),
            (encode(&Request::Ping {}).unwrap(), br#"{"type":"Ping"}"#),
            (
                encode(&Reply::Hello {
                    protocol_version: 1,
                })
                .unwrap(),
                br#"{"type":"Hello","protocol_version":1}"#,
            ),
            (
                encode(&Reply::Pong {
                    helper_version: Version {
                        major: 0,
                        minor: 1,
                        patch: 2,
                    },
                })
                .unwrap(),
                br#"{"type":"Pong","helper_version":{"major":0,"minor":1,"patch":2}}"#,
            ),
            (
                encode(&Reply::Error {
                    code: IpcError::PeerRejected,
                })
                .unwrap(),
                br#"{"type":"Error","code":"PeerRejected"}"#,
            ),
        ];
        for (frame, want) in cases {
            assert_eq!(body(&frame), want);
        }
    }

    #[test]
    fn decode_reply_refuses_extra_fields() {
        let cases: [(&[u8], &[u8]); 3] = [
            (
                br#"{"type":"Hello","protocol_version":1}"#,
                br#"{"type":"Hello","protocol_version":1,"x":1}"#,
            ),
            (
                br#"{"type":"Pong","helper_version":{"major":1,"minor":2,"patch":3}}"#,
                br#"{"type":"Pong","helper_version":{"major":1,"minor":2,"patch":3},"x":1}"#,
            ),
            (
                br#"{"type":"Error","code":"Malformed"}"#,
                br#"{"type":"Error","code":"Malformed","x":1}"#,
            ),
        ];
        for (good, extra) in cases {
            assert!(
                decode_reply(good).is_ok(),
                "{}",
                String::from_utf8_lossy(good)
            );
            assert_eq!(
                decode_reply(extra),
                Err(IpcError::Malformed),
                "{}",
                String::from_utf8_lossy(extra)
            );
        }
        let more: [&[u8]; 4] = [
            br#"{"type":"Pong","helper_version":{"major":1,"minor":2,"patch":3,"pre":"x"}}"#,
            br#"{"type":"Error","code":"TestOnlyCodeXyz"}"#,
            br#"{"type":"Ping"}"#,
            b"garbage",
        ];
        for input in more {
            assert_eq!(
                decode_reply(input),
                Err(IpcError::Malformed),
                "{}",
                String::from_utf8_lossy(input)
            );
        }
    }

    #[test]
    fn version_parses_only_three_numbers() {
        assert_eq!(
            "0.1.0".parse(),
            Ok(Version {
                major: 0,
                minor: 1,
                patch: 0
            })
        );
        assert_eq!(
            "4294967295.0.7".parse(),
            Ok(Version {
                major: u32::MAX,
                minor: 0,
                patch: 7
            })
        );
        for bad in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.2.-3",
            "1.2.+3",
            "1..3",
            "1.2.3-beta",
            "4294967296.0.0",
        ] {
            assert_eq!(bad.parse::<Version>(), Err(BadVersion), "{bad}");
        }
        assert_eq!(
            Version {
                major: 9,
                minor: 8,
                patch: 7
            }
            .to_string(),
            "9.8.7"
        );
    }

    /// Task 013 T06 (§8b Guard 1): `ProbeFingerprint` decodes only as `{type, profile}` with
    /// 001's fields; the last malformed row's key is defined here.
    #[test]
    fn probe_request_shapes() {
        use crate::ipc::test_fixtures::{self, probe_json, profile_json};
        use serde_json::json;
        let p = profile_json();
        assert_eq!(
            decode_request(probe_json(&p).as_bytes()),
            Ok(test_fixtures::probe_request())
        );
        let with = |key: &str, value: serde_json::Value| {
            let mut q = profile_json();
            q[key] = value;
            probe_json(&q)
        };
        let malformed = [
            (
                "extra secret",
                format!(
                    r#"{{"type":"ProbeFingerprint","profile":{p},"secret":{{"Password":"pw"}}}}"#
                ),
            ),
            (
                "extra args",
                format!(r#"{{"type":"ProbeFingerprint","profile":{p},"args":["-x"]}}"#),
            ),
            (
                "extra test-defined key",
                format!(r#"{{"type":"ProbeFingerprint","profile":{p},"x_test_only_7f":1}}"#),
            ),
            ("no profile", r#"{"type":"ProbeFingerprint"}"#.to_owned()),
            ("protocol ssh", with("protocol", json!("ssh"))),
            ("server -s x", with("server_url", json!("-s x"))),
            ("profile extra secret", with("secret", json!("pw"))),
            (
                "bad pin in profile",
                with("server_fingerprint", json!("pin-sha256:abc")),
            ),
            (
                "duplicate profile",
                format!(r#"{{"type":"ProbeFingerprint","profile":{p},"profile":{p}}}"#),
            ),
            (
                "type not first",
                format!(r#"{{"profile":{p},"type":"ProbeFingerprint"}}"#),
            ),
            ("trailing data", format!("{} {{}}", probe_json(&p))),
        ];
        for (name, body) in malformed {
            assert_eq!(
                decode_request(body.as_bytes()),
                Err(IpcError::Malformed),
                "{name}"
            );
        }
        for name in ["probeFingerprint", "ProbeFingerprintV2", "Probe"] {
            let body = format!(r#"{{"type":"{name}","profile":{p}}}"#);
            assert_eq!(
                decode_request(body.as_bytes()),
                Err(IpcError::UnknownCommand),
                "{name}"
            );
        }
        assert_eq!(KNOWN_REQUESTS.len(), 11);
        assert!(KNOWN_REQUESTS.contains(&"ProbeFingerprint"));
        // The encoded request has exactly the keys `type` and `profile`.
        let frame = encode(&test_fixtures::probe_request()).unwrap();
        let v: serde_json::Value = serde_json::from_slice(body(&frame)).unwrap();
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["profile", "type"]);
    }

    /// Task 013 T07: the probe replies round-trip; a pin failing 001's rule, an extra field or an
    /// unknown reason is `Malformed`.
    #[test]
    fn probe_reply_shapes() {
        const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
        let ok = format!(r#"{{"type":"Fingerprint","pin":"{PIN}"}}"#);
        assert_eq!(
            decode_reply(ok.as_bytes()),
            Ok(Reply::Fingerprint {
                pin: Fingerprint::try_from(PIN).unwrap()
            })
        );
        for (wire, reason) in [
            ("Network", ProbeFailure::Network),
            ("Timeout", ProbeFailure::Timeout),
            ("Shutdown", ProbeFailure::Shutdown),
        ] {
            let body = format!(r#"{{"type":"ProbeFailed","reason":"{wire}"}}"#);
            assert_eq!(
                decode_reply(body.as_bytes()),
                Ok(Reply::ProbeFailed { reason })
            );
        }
        assert_eq!(
            decode_reply(br#"{"type":"Refused","error":"Busy"}"#),
            Ok(Reply::Refused {
                error: TunnelError::Busy
            })
        );
        for bad in [
            r#"{"type":"Fingerprint","pin":"pin-sha256:abc"}"#.to_owned(),
            r#"{"type":"Fingerprint","pin":"sha1:abc"}"#.to_owned(),
            r#"{"type":"Fingerprint"}"#.to_owned(),
            format!(r#"{{"type":"Fingerprint","pin":"{PIN}","x":1}}"#),
            r#"{"type":"ProbeFailed","reason":"Other"}"#.to_owned(),
            r#"{"type":"ProbeFailed","reason":"network"}"#.to_owned(),
            r#"{"type":"ProbeFailed","reason":"Network","x":1}"#.to_owned(),
        ] {
            assert_eq!(
                decode_reply(bad.as_bytes()),
                Err(IpcError::Malformed),
                "{bad}"
            );
        }
    }

    fn any_version() -> impl Strategy<Value = Version> {
        (any::<u32>(), any::<u32>(), any::<u32>()).prop_map(|(major, minor, patch)| Version {
            major,
            minor,
            patch,
        })
    }

    use crate::ipc::test_fixtures::{self, ID, connect_json, profile_json};
    use serde_json::{Value, json};

    fn decode_str(s: &str) -> Result<Request, IpcError> {
        decode_request(s.as_bytes())
    }

    fn with_profile(key: &str, value: Value) -> String {
        let mut p = profile_json();
        p[key] = value;
        connect_json(&p, &json!({"Password": "pw"}))
    }

    fn without_profile_key(key: &str) -> String {
        let mut p = profile_json();
        p.as_object_mut().unwrap().remove(key);
        connect_json(&p, &json!({"Password": "pw"}))
    }

    /// The §8b Guard 1 `Connect` shapes, by name; T41 sends the same list through the Helper.
    #[allow(clippy::too_many_lines, reason = "one flat table")]
    pub(crate) fn refused_connect_shapes() -> Vec<(&'static str, String)> {
        let p = profile_json();
        let pw = json!({"Password": "pw"});
        let mut long_lf = "a".repeat(2048);
        long_lf.replace_range(1000..1001, "\n");
        let mut rows: Vec<(&'static str, String)> = vec![
            (
                "extra top-level args",
                format!(r#"{{"type":"Connect","profile":{p},"secret":{pw},"args":["-x"]}}"#),
            ),
            (
                "extra top-level binary",
                format!(r#"{{"type":"Connect","profile":{p},"secret":{pw},"binary":"/bin/sh"}}"#),
            ),
            (
                "extra top-level script",
                format!(r#"{{"type":"Connect","profile":{p},"secret":{pw},"script":"/tmp/x"}}"#),
            ),
            ("profile extra args", with_profile("args", json!(["-x"]))),
            (
                "profile extra binary",
                with_profile("binary", json!("/bin/sh")),
            ),
            (
                "profile extra script",
                with_profile("script", json!("/tmp/x")),
            ),
            (
                "protocol openvpn",
                with_profile("protocol", json!("openvpn")),
            ),
            (
                "server url -s /tmp/x",
                with_profile("server_url", json!("-s /tmp/x")),
            ),
            (
                "username --script=x",
                with_profile("username", json!("--script=x")),
            ),
            ("username with LF", with_profile("username", json!("a\nb"))),
            (
                "2 KiB password with LF",
                connect_json(&p, &json!({ "Password": long_lf })),
            ),
            (
                "password LF",
                connect_json(&p, &json!({"Password": "a\nb"})),
            ),
            (
                "password CR",
                connect_json(&p, &json!({"Password": "a\rb"})),
            ),
            (
                "password NUL",
                connect_json(&p, &json!({"Password": "a\u{0}b"})),
            ),
            (
                "password only LF",
                connect_json(&p, &json!({"Password": "\n"})),
            ),
            ("secret empty object", connect_json(&p, &json!({}))),
            (
                "secret empty password",
                connect_json(&p, &json!({"Password": ""})),
            ),
            ("secret a string", connect_json(&p, &json!("x"))),
            (
                "secret test-defined kind",
                connect_json(&p, &json!({"TestOnlySecretXyz": "x"})),
            ),
            // Task 008 accepts `{"Cookie": <value>}`; a value its rule refuses stays refused.
            (
                "secret Cookie refused by the cookie rule",
                connect_json(&p, &json!({"Cookie": " x"})),
            ),
            ("secret Totp", connect_json(&p, &json!({"Totp": "x"}))),
            (
                "missing profile",
                format!(r#"{{"type":"Connect","secret":{pw}}}"#),
            ),
            (
                "missing secret",
                format!(r#"{{"type":"Connect","profile":{p}}}"#),
            ),
            (
                "id not v4",
                with_profile("id", json!("3f2b8c1e-9a4d-1b6e-8f10-2a3b4c5d6e7f")),
            ),
            ("id path", with_profile("id", json!("/bin/sh"))),
            (
                "duplicate username",
                format!(
                    r#"{{"type":"Connect","profile":{{"id":"{ID}","name":"W","server_url":"h","protocol":"anyconnect","username":"alice","username":"--script=x"}},"secret":{pw}}}"#
                ),
            ),
            (
                "duplicate secret",
                format!(
                    r#"{{"type":"Connect","profile":{p},"secret":{pw},"secret":{{"Password":"a\nb"}}}}"#
                ),
            ),
            (
                "secret with two kinds",
                connect_json(&p, &json!({"Password": "x", "Cookie": "y"})),
            ),
            (
                "duplicate type",
                format!(r#"{{"type":"Connect","profile":{p},"secret":{pw},"type":"Exec"}}"#),
            ),
        ];
        for key in [
            "id",
            "name",
            "server_url",
            "protocol",
            "username",
            "routing",
            "dns",
        ] {
            rows.push(("profile missing a required key", without_profile_key(key)));
        }
        rows
    }

    /// T04: each §8b Guard 1 `Connect` shape and every 001 §8b field shape → `Malformed`.
    #[test]
    fn connect_refused_shapes() {
        assert!(decode_str(&with_profile("name", json!("ok"))).is_ok());
        let single = format!(
            r#"{{"type":"Connect","profile":{{"id":"{ID}","name":"W","server_url":"h","protocol":"anyconnect","username":"alice","routing":{{"mode":"server","include":[],"extra":[]}},"dns":{{"mode":"server","servers":[],"search_domains":[]}},"kill_switch":false,"allow_lan":false}},"secret":{{"Password":"pw"}}}}"#
        );
        assert!(
            decode_str(&single).is_ok(),
            "the duplicate-key rows differ only by the duplicate"
        );
        for (name, body) in refused_connect_shapes() {
            assert_eq!(decode_str(&body), Err(IpcError::Malformed), "{name}");
        }
        for (field, value, _) in crate::profile::test_shapes::refused_field_shapes() {
            let key = field.to_string();
            let body = with_profile(&key, json!(value));
            assert_eq!(decode_str(&body), Err(IpcError::Malformed), "{key}");
        }
        for t in [0i64, 9, 3601, -1] {
            assert_eq!(
                decode_str(&with_profile("reconnect_timeout_secs", json!(t))),
                Err(IpcError::Malformed),
                "{t}"
            );
        }
        let unknown: [&str; 2] = [
            r#"{"type":"Exec"}"#,
            r#"{"type":"TestOnlyCommandXyz","path":"/bin/sh"}"#,
        ];
        for body in unknown {
            assert_eq!(decode_str(body), Err(IpcError::UnknownCommand), "{body}");
        }
        for body in [
            r#"{"type":"Disconnect","path":"/bin/sh"}"#,
            r#"{"type":"Status","x":1}"#,
            r#"{"type":"Disconnect","binary":"/bin/sh"}"#,
            r#"{"type":"Status","type":"Status"}"#,
        ] {
            assert_eq!(decode_str(body), Err(IpcError::Malformed), "{body}");
        }
    }

    /// The refused `routing` values of a wire Profile (task 025, §8b Guard 1): the `routing`
    /// object's own shapes, then each refused network in `include` (`only` mode) and in `extra`.
    pub(crate) fn refused_routing_shapes() -> Vec<(String, Value)> {
        let r = |mode: &str, include: &[&str], extra: &[&str]| json!({"mode": mode, "include": include, "extra": extra});
        let many: Vec<String> = (0..65).map(|i| format!("10.{i}.0.0/16")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let mut rows = vec![
            ("not an object".to_owned(), json!("server")),
            ("null".to_owned(), Value::Null),
            (
                "missing mode".to_owned(),
                json!({"include": [], "extra": []}),
            ),
            (
                "missing include".to_owned(),
                json!({"mode": "server", "extra": []}),
            ),
            (
                "missing extra".to_owned(),
                json!({"mode": "server", "include": []}),
            ),
            (
                "unknown key".to_owned(),
                json!({"mode": "server", "include": [], "extra": [], "exclude": []}),
            ),
            (
                "script key".to_owned(),
                json!({"mode": "server", "include": [], "extra": [], "script": "/bin/sh"}),
            ),
            ("mode Only".to_owned(), r("Only", &[], &[])),
            ("mode all".to_owned(), r("all", &[], &[])),
            (
                "mode number".to_owned(),
                json!({"mode": 1, "include": [], "extra": []}),
            ),
            ("only without include".to_owned(), r("only", &[], &[])),
            (
                "server with include".to_owned(),
                r("server", &["10.0.0.0/8"], &[]),
            ),
            ("65 includes".to_owned(), r("only", &many, &[])),
            ("65 extras".to_owned(), r("server", &[], &many)),
            (
                "duplicate".to_owned(),
                r("only", &["10.0.0.0/8"], &["10.0.0.0/8"]),
            ),
            (
                "include not strings".to_owned(),
                json!({"mode": "only", "include": [10], "extra": []}),
            ),
        ];
        for shape in [
            "10.0.0.0/8; rm -rf /",
            "$(id)",
            "`id`",
            "10.0.0.1/8",
            "0.0.0.0/0",
            "::/0",
            "127.0.0.0/8",
            "169.254.0.0/16",
            "fe80::/10",
            "fe80::/16",
            "224.0.0.0/4",
            "224.0.0.0/8",
            "10.0.0.0/\n8",
            "10.0.0.0/8\n",
            "10.0.0.0/33",
            "::ffff:0.0.0.0/96",
            "2001:0db8:0000:0000:0000:0000:0000:0000/32",
        ] {
            rows.push((format!("include {shape:?}"), r("only", &[shape], &[])));
            rows.push((format!("extra {shape:?}"), r("server", &[], &[shape])));
        }
        rows
    }

    /// T10 (task 025, AC2, §8b Guard 1 at the Helper's decode): a `Connect` (password and
    /// cookie) or a `ProbeFingerprint` whose `routing` is refused is `Malformed`; valid routing
    /// round-trips.
    #[test]
    fn routing_shapes_on_the_wire() {
        use crate::ipc::test_fixtures::probe_json;
        let good = json!({"mode": "only", "include": ["10.0.0.0/8", "2001:db8::/32"], "extra": ["172.16.0.0/12"]});
        let req = decode_str(&with_profile("routing", good.clone())).unwrap();
        let Request::Connect { profile, .. } = &req else {
            panic!("not a Connect");
        };
        let routing = profile.profile().fields().routing();
        assert_eq!(routing.mode(), crate::profile::RoutingMode::Only);
        assert_eq!(routing.include().len(), 2);
        let back: Value = serde_json::from_slice(body(&encode(&req).unwrap())).unwrap();
        assert_eq!(back["profile"]["routing"], good);
        for (name, routing) in refused_routing_shapes() {
            let mut p = profile_json();
            p["routing"] = routing;
            for body in [
                connect_json(&p, &json!({"Password": "pw"})),
                connect_json(&p, &json!({"Cookie": "abc"})),
                probe_json(&p),
            ] {
                assert_eq!(
                    decode_str(&body),
                    Err(IpcError::Malformed),
                    "{name}: {body}"
                );
            }
        }
    }

    /// The §8b hostile shapes of task 026 (each refused as a server and as a search domain).
    pub(crate) const HOSTILE_DNS: [&str; 15] = [
        "1.1.1.1; id",
        "$(id)",
        "8.8.8.8\n",
        "127.0.0.1",
        "0.0.0.0",
        "224.0.0.1",
        "fe80::1",
        "-x.com",
        "x..com",
        "a.com.",
        "exa mple.com",
        "*.com",
        "`id`",
        "255.255.255.255",
        "::ffff:9.9.9.9",
    ];

    /// The refused `dns` values of a wire Profile (task 026, §8b Guard 1): the `dns` object's
    /// own shapes, the list and mode rules, then each §8b shape as a server and as a search
    /// domain (plus a 64-byte label and a 254-byte name as a domain).
    pub(crate) fn refused_dns_shapes() -> Vec<(String, Value)> {
        let d = |mode: &str, servers: &[&str], domains: &[&str]| json!({"mode": mode, "servers": servers, "search_domains": domains});
        let label64 = format!("{}.example", "a".repeat(64));
        let name254 = format!(
            "{}.{}.{}.{}",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(62)
        );
        let nine: Vec<String> = (0..9).map(|i| format!("d{i}.example")).collect();
        let nine: Vec<&str> = nine.iter().map(String::as_str).collect();
        let mut rows = vec![
            ("not an object".to_owned(), json!("custom")),
            ("null".to_owned(), Value::Null),
            ("a list".to_owned(), json!(["custom"])),
            (
                "missing mode".to_owned(),
                json!({"servers": [], "search_domains": []}),
            ),
            (
                "missing servers".to_owned(),
                json!({"mode": "server", "search_domains": []}),
            ),
            (
                "missing search_domains".to_owned(),
                json!({"mode": "server", "servers": []}),
            ),
            (
                "script key".to_owned(),
                json!({"mode": "server", "servers": [], "search_domains": [], "script": "/bin/sh"}),
            ),
            ("mode Custom".to_owned(), d("Custom", &["9.9.9.9"], &[])),
            (
                "mode number".to_owned(),
                json!({"mode": 1, "servers": [], "search_domains": []}),
            ),
            (
                "servers a string".to_owned(),
                json!({"mode": "custom", "servers": "9.9.9.9", "search_domains": []}),
            ),
            (
                "servers not strings".to_owned(),
                json!({"mode": "custom", "servers": [9], "search_domains": []}),
            ),
            (
                "5 servers".to_owned(),
                d(
                    "custom",
                    &["9.9.9.9", "1.1.1.1", "8.8.8.8", "8.8.4.4", "9.9.9.10"],
                    &[],
                ),
            ),
            ("9 domains".to_owned(), d("custom", &["9.9.9.9"], &nine)),
            ("custom without a server".to_owned(), d("custom", &[], &[])),
            (
                "server with a server".to_owned(),
                d("server", &["9.9.9.9"], &[]),
            ),
            (
                "server with a domain".to_owned(),
                d("server", &[], &["corp.example"]),
            ),
            (
                "duplicate server".to_owned(),
                d("custom", &["2001:db8::1", "2001:DB8::1"], &[]),
            ),
            (
                "duplicate domain".to_owned(),
                d("custom", &["9.9.9.9"], &["corp.example", "CORP.example"]),
            ),
            (
                "64-byte label".to_owned(),
                d("custom", &["9.9.9.9"], &[label64.as_str()]),
            ),
            (
                "254-byte name".to_owned(),
                d("custom", &["9.9.9.9"], &[name254.as_str()]),
            ),
        ];
        for shape in HOSTILE_DNS {
            rows.push((format!("server {shape:?}"), d("custom", &[shape], &[])));
            rows.push((
                format!("domain {shape:?}"),
                d("custom", &["9.9.9.9"], &[shape]),
            ));
        }
        rows
    }

    /// T13 (task 026, AC2, §8b Guard 1 at the Helper's decode): a `Connect` (password and
    /// cookie) or a `ProbeFingerprint` whose `dns` is refused or missing is `Malformed`; a valid
    /// `custom` value round-trips (as stored).
    #[test]
    fn dns_shapes_on_the_wire() {
        use crate::ipc::test_fixtures::probe_json;
        let good = json!({"mode": "custom", "servers": ["9.9.9.9", "2620:fe::fe"], "search_domains": ["corp.example"]});
        let req = decode_str(&with_profile("dns", good.clone())).unwrap();
        let Request::Connect { profile, .. } = &req else {
            panic!("not a Connect");
        };
        let dns = profile.profile().fields().dns();
        assert_eq!(dns.mode(), crate::profile::DnsMode::Custom);
        assert_eq!(dns.servers().len(), 2);
        assert_eq!(dns.search_domains().len(), 1);
        let back: Value = serde_json::from_slice(body(&encode(&req).unwrap())).unwrap();
        assert_eq!(back["profile"]["dns"], good);
        let mut missing = profile_json();
        missing.as_object_mut().unwrap().remove("dns");
        let mut rows = refused_dns_shapes();
        let shapes = rows.len();
        rows.push(("dns missing".into(), Value::Null));
        for (i, (name, dns)) in rows.into_iter().enumerate() {
            let p = if i == shapes {
                missing.clone()
            } else {
                let mut p = profile_json();
                p["dns"] = dns;
                p
            };
            for body in [
                connect_json(&p, &json!({"Password": "pw"})),
                connect_json(&p, &json!({"Cookie": "abc"})),
                probe_json(&p),
            ] {
                assert_eq!(
                    decode_str(&body),
                    Err(IpcError::Malformed),
                    "{name}: {body}"
                );
            }
        }
    }

    /// T18 (task 026, AC4) and T12 (task 032): the command set is exactly these eleven names
    /// (task 032 added `KillSwitchOff`), none about DNS.
    #[test]
    fn command_set_is_unchanged() {
        assert_eq!(
            KNOWN_REQUESTS,
            [
                "Hello",
                "Ping",
                "Connect",
                "Disconnect",
                "Status",
                "Subscribe",
                "ProbeFingerprint",
                "Suspend",
                "Kick",
                "ProvideOtp",
                "KillSwitchOff",
            ]
        );
        assert!(
            KNOWN_REQUESTS
                .iter()
                .all(|n| !n.to_lowercase().contains("dns"))
        );
    }

    /// T30: a `Connect` with each `Secret` shape; every refused one is `Malformed`.
    #[test]
    fn connect_secret_shapes() {
        let p = profile_json();
        let Ok(Request::Connect {
            secret: Secret::Cookie(c),
            ..
        }) = decode_str(&connect_json(&p, &json!({ "Cookie": "v" })))
        else {
            panic!("cookie refused");
        };
        assert_eq!(secrecy::ExposeSecret::expose_secret(&c), "v");
        let long = "a".repeat(4097);
        let bad = [
            json!({ "Cookie": "" }),
            json!({ "Cookie": long }),
            json!({ "Cookie": " v" }),
            json!({ "Cookie": "a'b" }),
            json!({ "Cookie": "é" }),
            json!({ "Cookie": 1 }),
            json!({ "Cookie": null }),
            json!({ "Password": "x", "Cookie": "y" }),
            json!({ "Totp": "x" }),
            json!({ "TestOnlyKind": "x" }),
        ];
        for secret in bad {
            assert_eq!(
                decode_str(&connect_json(&p, &secret)),
                Err(IpcError::Malformed),
                "{secret}"
            );
        }
    }

    /// T34: `CookieIssued` round-trips; a bad cookie or a wrong field is `Malformed`.
    #[test]
    fn cookie_issued_reply_shapes() {
        let id = ProfileId::parse(ID).unwrap();
        let reply = Reply::CookieIssued {
            profile_id: id,
            cookie: SessionCookie::from_bytes(b"MRHSession=a; F5_ST=b").unwrap(),
        };
        let frame = encode(&reply).unwrap();
        assert_eq!(
            std::str::from_utf8(body(&frame)).unwrap(),
            format!(
                r#"{{"type":"CookieIssued","profile_id":"{ID}","cookie":"MRHSession=a; F5_ST=b"}}"#
            )
        );
        assert_eq!(decode_reply(body(&frame)), Ok(reply.clone()));
        assert!(format!("{reply:?}").contains("cookie: SessionCookie([REDACTED])"));
        assert!(!format!("{reply:?}").contains("MRHSession"));
        for bad in [
            format!(r#"{{"type":"CookieIssued","profile_id":"{ID}","cookie":"v","x":1}}"#),
            format!(r#"{{"type":"CookieIssued","profile_id":"{ID}","cookie":" v"}}"#),
            format!(r#"{{"type":"CookieIssued","profile_id":"{ID}","cookie":""}}"#),
            r#"{"type":"CookieIssued","cookie":"v"}"#.to_owned(),
            format!(r#"{{"type":"CookieIssued","profile_id":"{ID}"}}"#),
        ] {
            assert_eq!(
                decode_reply(bad.as_bytes()),
                Err(IpcError::Malformed),
                "{bad}"
            );
        }
    }

    /// T05 (decode side): the password boundaries through a whole `Connect`.
    #[test]
    fn connect_password_boundaries() {
        let p = profile_json();
        for ok in ["a".repeat(1024), "😀".repeat(256), " pw ".to_owned()] {
            let Ok(Request::Connect {
                secret: Secret::Password(pw),
                ..
            }) = decode_str(&connect_json(&p, &json!({ "Password": ok })))
            else {
                panic!("refused {}", ok.len());
            };
            assert_eq!(secrecy::ExposeSecret::expose_secret(&pw), ok.as_str());
        }
        for bad in ["a".repeat(1025), format!("{}é", "a".repeat(1023))] {
            assert_eq!(
                decode_str(&connect_json(&p, &json!({ "Password": bad }))),
                Err(IpcError::Malformed)
            );
        }
    }

    /// T56: the hand-written seed runs (not serde's tag-buffering derive): key order matters, and
    /// escaped passwords decode exactly.
    #[test]
    fn decoder_buffers_nothing() {
        let p = profile_json();
        let late = format!(r#"{{"profile":{p},"secret":{{"Password":"pw"}},"type":"Connect"}}"#);
        assert_eq!(decode_str(&late), Err(IpcError::Malformed));
        assert_eq!(
            decode_str(r#"{"x":1,"type":"Exec"}"#),
            Err(IpcError::Malformed)
        );
        let first = format!(r#"{{"type":"Connect","profile":{p},"secret":{{"Password":"pw"}}}}"#);
        assert_eq!(decode_str(&first), Ok(test_fixtures::connect_request("pw")));
        let escaped =
            format!(r#"{{"type":"Connect","profile":{p},"secret":{{"Password":"a\"b\\cé"}}}}"#);
        assert_eq!(
            decode_str(&escaped),
            Ok(test_fixtures::connect_request("a\"b\\cé"))
        );
    }

    /// T06: the documented wire shapes of the new messages.
    #[test]
    #[allow(clippy::too_many_lines, reason = "one flat table")]
    fn tunnel_messages_have_their_documented_wire_shape() {
        use crate::ipc::{ExitKind, ExitReason, UnavailableReason};
        let id = ProfileId::parse(ID).unwrap();
        let connect = String::from_utf8(
            body(&encode(&test_fixtures::connect_request("pw")).unwrap()).to_vec(),
        )
        .unwrap();
        assert_eq!(
            connect,
            format!(
                r#"{{"type":"Connect","profile":{{"id":"{ID}","name":"Work","server_url":"https://vpn.example.com","protocol":"anyconnect","username":"alice","auth_group":"Staff","reconnect_timeout_secs":60,"server_fingerprint":null,"routing":{{"mode":"server","include":[],"extra":[]}},"dns":{{"mode":"server","servers":[],"search_domains":[]}},"kill_switch":false,"allow_lan":false}},"secret":{{"Password":"pw"}}}}"#
            )
        );
        let cases: Vec<(Vec<u8>, String)> = vec![
            (
                encode(&Request::Disconnect {}).unwrap(),
                r#"{"type":"Disconnect"}"#.into(),
            ),
            (
                encode(&Request::Status {}).unwrap(),
                r#"{"type":"Status"}"#.into(),
            ),
            (
                encode(&Reply::Connecting { profile_id: id }).unwrap(),
                format!(r#"{{"type":"Connecting","profile_id":"{ID}"}}"#),
            ),
            (
                encode(&Reply::Disconnected {
                    how: Teardown::Clean,
                })
                .unwrap(),
                r#"{"type":"Disconnected","how":"Clean"}"#.into(),
            ),
            (
                encode(&Reply::Disconnected {
                    how: Teardown::Terminated,
                })
                .unwrap(),
                r#"{"type":"Disconnected","how":"Terminated"}"#.into(),
            ),
            (
                encode(&Reply::Disconnected {
                    how: Teardown::Killed,
                })
                .unwrap(),
                r#"{"type":"Disconnected","how":"Killed"}"#.into(),
            ),
            (
                encode(&Reply::Status {
                    state: TunnelState::Idle {},
                    kill_switch: crate::killswitch::KillSwitchStatus::Inactive,
                })
                .unwrap(),
                r#"{"type":"Status","state":{"kind":"Idle"},"kill_switch":"Inactive"}"#.into(),
            ),
            (
                encode(&Reply::Status {
                    state: TunnelState::Connecting { profile_id: id },
                    kill_switch: crate::killswitch::KillSwitchStatus::Inactive,
                })
                .unwrap(),
                format!(
                    r#"{{"type":"Status","state":{{"kind":"Connecting","profile_id":"{ID}"}},"kill_switch":"Inactive"}}"#
                ),
            ),
            (
                encode(&Reply::Status {
                    state: TunnelState::Exited {
                        profile_id: id,
                        reason: ExitReason::Exited {
                            code_or_signal: ExitKind::Code(2),
                        },
                        at: 1_700_000_000,
                        was_connected: true,
                    },
                    kill_switch: crate::killswitch::KillSwitchStatus::Inactive,
                })
                .unwrap(),
                format!(
                    r#"{{"type":"Status","state":{{"kind":"Exited","profile_id":"{ID}","reason":{{"Exited":{{"code_or_signal":{{"Code":2}}}}}},"at":1700000000,"was_connected":true}},"kill_switch":"Inactive"}}"#
                ),
            ),
            (
                encode(&Reply::Status {
                    state: TunnelState::Exited {
                        profile_id: id,
                        reason: ExitReason::Exited {
                            code_or_signal: ExitKind::Signal(11),
                        },
                        at: 1_700_000_000,
                        was_connected: true,
                    },
                    kill_switch: crate::killswitch::KillSwitchStatus::Inactive,
                })
                .unwrap(),
                format!(
                    r#"{{"type":"Status","state":{{"kind":"Exited","profile_id":"{ID}","reason":{{"Exited":{{"code_or_signal":{{"Signal":11}}}}}},"at":1700000000,"was_connected":true}},"kill_switch":"Inactive"}}"#
                ),
            ),
            (
                encode(&Reply::Status {
                    state: TunnelState::Exited {
                        profile_id: id,
                        reason: ExitReason::Exited {
                            code_or_signal: ExitKind::Other,
                        },
                        at: 1_700_000_000,
                        was_connected: true,
                    },
                    kill_switch: crate::killswitch::KillSwitchStatus::Inactive,
                })
                .unwrap(),
                format!(
                    r#"{{"type":"Status","state":{{"kind":"Exited","profile_id":"{ID}","reason":{{"Exited":{{"code_or_signal":"Other"}}}},"at":1700000000,"was_connected":true}},"kill_switch":"Inactive"}}"#
                ),
            ),
            (
                encode(&Reply::Refused {
                    error: TunnelError::AlreadyConnected,
                })
                .unwrap(),
                r#"{"type":"Refused","error":"AlreadyConnected"}"#.into(),
            ),
            (
                encode(&Reply::Refused {
                    error: TunnelError::NotConnected,
                })
                .unwrap(),
                r#"{"type":"Refused","error":"NotConnected"}"#.into(),
            ),
            (
                encode(&Reply::Refused {
                    error: TunnelError::SpawnFailed,
                })
                .unwrap(),
                r#"{"type":"Refused","error":"SpawnFailed"}"#.into(),
            ),
        ];
        for (frame, want) in cases {
            assert_eq!(String::from_utf8(body(&frame).to_vec()).unwrap(), want);
        }
        for (reason, name) in [
            (UnavailableReason::CopyInvalid, "CopyInvalid"),
            (UnavailableReason::CopyCheckTimeout, "CopyCheckTimeout"),
            (UnavailableReason::VersionSpawn, "VersionSpawn"),
            (UnavailableReason::VersionTimeout, "VersionTimeout"),
            (UnavailableReason::VersionExit, "VersionExit"),
            (UnavailableReason::VersionUnsupported, "VersionUnsupported"),
        ] {
            let frame = encode(&Reply::Refused {
                error: TunnelError::OpenconnectUnavailable { reason },
            })
            .unwrap();
            assert_eq!(
                String::from_utf8(body(&frame).to_vec()).unwrap(),
                format!(
                    r#"{{"type":"Refused","error":{{"OpenconnectUnavailable":{{"reason":"{name}"}}}}}}"#
                )
            );
        }
        for extra in [
            format!(r#"{{"type":"Connecting","profile_id":"{ID}","x":1}}"#),
            r#"{"type":"Disconnected","how":"Clean","x":1}"#.to_owned(),
            r#"{"type":"Status","state":{"kind":"Idle"},"kill_switch":"Inactive","x":1}"#
                .to_owned(),
            r#"{"type":"Status","state":{"kind":"Idle","x":1},"kill_switch":"Inactive"}"#
                .to_owned(),
            r#"{"type":"Refused","error":"NotConnected","x":1}"#.to_owned(),
            r#"{"type":"Refused","error":{"OpenconnectUnavailable":{"reason":"CopyInvalid","x":1}}}"#
                .to_owned(),
            r#"{"type":"Connecting","profile_id":"not-a-uuid"}"#.to_owned(),
            // T6 (task 031): the pre-031 `Pin` reason no longer decodes.
            r#"{"type":"Refused","error":{"OpenconnectUnavailable":{"reason":"Pin"}}}"#.to_owned(),
        ] {
            assert_eq!(
                decode_reply(extra.as_bytes()),
                Err(IpcError::Malformed),
                "{extra}"
            );
        }
    }

    const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

    /// T19 (task 007): the documented wire shapes of `Subscribe`, `StateChanged` and the new codes;
    /// refused shapes of a state.
    #[test]
    #[allow(clippy::too_many_lines, reason = "one flat table")]
    fn subscribe_messages_have_their_documented_wire_shape() {
        use crate::ipc::{ExitKind, ExitReason};
        use crate::profile::Fingerprint;
        let id = ProfileId::parse(ID).unwrap();
        let pin = || Fingerprint::try_from(PIN).unwrap();
        let state = |state: TunnelState| {
            String::from_utf8(body(&encode(&Reply::StateChanged { state }).unwrap()).to_vec())
                .unwrap()
        };
        let exited = |reason: ExitReason| TunnelState::Exited {
            profile_id: id,
            reason,
            at: 7,
            was_connected: false,
        };
        let cases: Vec<(String, String)> = vec![
            (
                String::from_utf8(body(&encode(&Request::Subscribe {}).unwrap()).to_vec()).unwrap(),
                r#"{"type":"Subscribe"}"#.into(),
            ),
            (
                state(TunnelState::Idle {}),
                r#"{"type":"StateChanged","state":{"kind":"Idle"}}"#.into(),
            ),
            (
                state(TunnelState::Connecting { profile_id: id }),
                format!(
                    r#"{{"type":"StateChanged","state":{{"kind":"Connecting","profile_id":"{ID}"}}}}"#
                ),
            ),
            (
                state(TunnelState::Connected {
                    profile_id: id,
                    ip: "10.0.0.5".parse().unwrap(),
                    since: 1_764_000_000,
                }),
                format!(
                    r#"{{"type":"StateChanged","state":{{"kind":"Connected","profile_id":"{ID}","ip":"10.0.0.5","since":1764000000}}}}"#
                ),
            ),
            (
                state(TunnelState::Connected {
                    profile_id: id,
                    ip: "2001:db8::5".parse().unwrap(),
                    since: 1,
                }),
                format!(
                    r#"{{"type":"StateChanged","state":{{"kind":"Connected","profile_id":"{ID}","ip":"2001:db8::5","since":1}}}}"#
                ),
            ),
            (
                state(TunnelState::Disconnecting {}),
                r#"{"type":"StateChanged","state":{"kind":"Disconnecting"}}"#.into(),
            ),
            (
                state(exited(ExitReason::AuthFailed)),
                format!(
                    r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":"AuthFailed","at":7,"was_connected":false}}}}"#
                ),
            ),
            (
                state(exited(ExitReason::CookieRejected)),
                format!(
                    r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":"CookieRejected","at":7,"was_connected":false}}}}"#
                ),
            ),
            (
                state(exited(ExitReason::CertUntrusted { pin: pin() })),
                format!(
                    r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":{{"CertUntrusted":{{"pin":"{PIN}"}}}},"at":7,"was_connected":false}}}}"#
                ),
            ),
            (
                state(exited(ExitReason::CertMismatch { pin: pin() })),
                format!(
                    r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":{{"CertMismatch":{{"pin":"{PIN}"}}}},"at":7,"was_connected":false}}}}"#
                ),
            ),
            (
                state(exited(ExitReason::Exited {
                    code_or_signal: ExitKind::Code(1),
                })),
                format!(
                    r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":{{"Exited":{{"code_or_signal":{{"Code":1}}}}}},"at":7,"was_connected":false}}}}"#
                ),
            ),
            (
                String::from_utf8(
                    body(
                        &encode(&Reply::Error {
                            code: IpcError::TooManySubscribers,
                        })
                        .unwrap(),
                    )
                    .to_vec(),
                )
                .unwrap(),
                r#"{"type":"Error","code":"TooManySubscribers"}"#.into(),
            ),
            (
                String::from_utf8(
                    body(
                        &encode(&Reply::Error {
                            code: IpcError::Lagged,
                        })
                        .unwrap(),
                    )
                    .to_vec(),
                )
                .unwrap(),
                r#"{"type":"Error","code":"Lagged"}"#.into(),
            ),
        ];
        for (got, want) in cases {
            assert_eq!(got, want);
            if want == r#"{"type":"Subscribe"}"# {
                assert_eq!(decode_request(want.as_bytes()), Ok(Request::Subscribe {}));
            } else {
                assert!(decode_reply(want.as_bytes()).is_ok(), "{want}");
            }
        }
        let short = &PIN[..PIN.len() - 2];
        for bad in [
            r#"{"type":"StateChanged","state":{"kind":"Idle"},"x":1}"#.to_owned(),
            r#"{"type":"StateChanged","state":{"kind":"Disconnecting","profile_id":"x"}}"#
                .to_owned(),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Connected","profile_id":"{ID}","ip":"10.0.0.5","since":1,"x":1}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Connected","profile_id":"{ID}","ip":"fe80::1%en0","since":1}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Connected","profile_id":"{ID}","ip":"999.1.1.1","since":1}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Connected","profile_id":"{ID}","ip":"10.0.0.5"}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":{{"CertUntrusted":{{"pin":"{short}="}}}},"at":7,"was_connected":false}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":{{"CertUntrusted":{{"pin":"$(x)"}}}},"at":7,"was_connected":false}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":{{"CertUntrusted":{{"pin":"{PIN}","x":1}}}},"at":7,"was_connected":false}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":"Exited","at":7,"was_connected":false}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":"TestOnlyReasonXyz","at":7,"was_connected":false}}}}"#
            ),
            // Task 010: `at` and `was_connected` are required and typed.
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":"AuthFailed","was_connected":true}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":"AuthFailed","at":7}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":"AuthFailed","at":"x","was_connected":true}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":"AuthFailed","at":-1,"was_connected":true}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":"AuthFailed","at":7,"was_connected":1}}}}"#
            ),
            format!(
                r#"{{"type":"StateChanged","state":{{"kind":"Exited","profile_id":"{ID}","reason":"AuthFailed","at":7,"was_connected":true,"x":1}}}}"#
            ),
            r#"{"type":"StateChanged","state":{"kind":"Running"}}"#.to_owned(),
            r#"{"type":"Error","code":"TestOnlyCodeXyz"}"#.to_owned(),
        ] {
            assert_eq!(
                decode_reply(bad.as_bytes()),
                Err(IpcError::Malformed),
                "{bad}"
            );
        }
    }

    /// T08, T09: `Debug` and refusal frames hold no planted password or username.
    #[test]
    fn connect_debug_and_errors_hold_no_secret() {
        const PW: &str = "PLANTED-pw-006";
        const USER: &str = "planted-user-006";
        let mut p = profile_json();
        p["username"] = json!(USER);
        let ok = decode_str(&connect_json(&p, &json!({ "Password": PW }))).unwrap();
        let mut session = crate::ipc::ServerSession::new(Version {
            major: 0,
            minor: 0,
            patch: 0,
        });
        let _ = session.handle(Ok(Request::Hello {
            protocol_version: crate::ipc::PROTOCOL_VERSION,
        }));
        let request_dbg = format!("{ok:?} {ok:#?}");
        let step = session.handle(Ok(ok));
        let crate::ipc::Step::Tunnel(cmd) = &step else {
            panic!("not a tunnel step")
        };
        for text in [
            request_dbg,
            format!("{step:?}"),
            format!("{cmd:?}"),
            format!("{:?}", test_fixtures::password(PW)),
        ] {
            assert!(!text.contains(PW), "{text}");
            assert!(!text.contains(USER), "{text}");
            assert!(text.contains("[REDACTED]"), "{text}");
        }
        assert!(format!("{step:?}").contains(ID));
        let mut bad = p.clone();
        bad["protocol"] = json!("openvpn");
        let code = decode_str(&connect_json(&bad, &json!({ "Password": PW }))).unwrap_err();
        let frame = encode(&Reply::Error { code }).unwrap();
        assert_eq!(body(&frame), br#"{"type":"Error","code":"Malformed"}"#);
        let code =
            decode_str(&connect_json(&p, &json!({ "Password": format!("{PW}\n") }))).unwrap_err();
        let text = format!("{code:?} {code}");
        assert!(!text.contains(PW), "{text}");
    }

    fn any_profile_id() -> impl Strategy<Value = ProfileId> {
        any::<[u8; 16]>().prop_map(|b| {
            let id = uuid::Builder::from_random_bytes(b).into_uuid();
            ProfileId::parse(&id.hyphenated().to_string()).unwrap()
        })
    }

    fn any_profile() -> impl Strategy<Value = ProfileWire> {
        let urls = [
            "https://vpn.example.com",
            "vpn.example.com:8443/a/b",
            "https://[2001:db8::1]:443",
            "10.0.0.1",
        ];
        (
            any_profile_id(),
            "[A-Za-z0-9 é]{1,64}",
            proptest::sample::select(urls.to_vec()),
            proptest::sample::select(crate::profile::Protocol::ALL.to_vec()),
            "[a-z][a-z0-9._@é-]{0,255}",
            proptest::option::of("[A-Za-z][A-Za-z0-9 ]{0,127}"),
            proptest::option::of(10i64..=3600),
            proptest::option::of(Just(format!(
                "pin-sha256:{}=",
                crate::profile::test_shapes::fingerprint_data()
            ))),
        )
            .prop_map(|(id, name, url, protocol, username, group, timeout, pin)| {
                let fields = crate::profile::ProfileFields::parse(&crate::profile::ProfileInput {
                    name,
                    server_url: url.to_owned(),
                    protocol: Some(protocol.as_str().to_owned()),
                    username,
                    auth_group: group,
                    reconnect_timeout_secs: timeout,
                    server_fingerprint: pin,
                    auth: None,
                    routing: crate::profile::RoutingInput::default(),
                    dns: crate::profile::DnsInput::default(),
                    allow_lan: false,
                    kill_switch: false,
                })
                .unwrap();
                ProfileWire::new(crate::profile::Profile::new(id, fields))
            })
    }

    fn any_password() -> impl Strategy<Value = String> {
        prop_oneof!["[ -~]{1,1024}", "[ -~é😀\t\"\\\\]{1,256}"]
    }

    fn any_request() -> impl Strategy<Value = Request> {
        prop_oneof![
            any::<u32>().prop_map(|protocol_version| Request::Hello { protocol_version }),
            proptest::strategy::LazyJust::new(|| Request::Ping {}),
            proptest::strategy::LazyJust::new(|| Request::Disconnect {}),
            proptest::strategy::LazyJust::new(|| Request::Status {}),
            proptest::strategy::LazyJust::new(|| Request::Subscribe {}),
            any_profile().prop_map(|profile| Request::ProbeFingerprint { profile }),
            proptest::strategy::LazyJust::new(|| Request::Suspend {}),
            proptest::strategy::LazyJust::new(|| Request::Kick {}),
            proptest::strategy::LazyJust::new(|| Request::KillSwitchOff {}),
            "[!-~]{1,64}".prop_map(|c| Request::ProvideOtp {
                code: OtpCode::parse(c.into()).unwrap()
            }),
            (any_profile(), any_password()).prop_map(|(profile, pw)| Request::Connect {
                profile,
                secret: Secret::Password(super::super::WirePassword::parse(pw.into()).unwrap()),
            }),
        ]
    }

    fn any_exit() -> impl Strategy<Value = crate::ipc::ExitKind> {
        use crate::ipc::ExitKind;
        prop_oneof![
            any::<i32>().prop_map(ExitKind::Code),
            any::<i32>().prop_map(ExitKind::Signal),
            Just(ExitKind::Other),
        ]
    }

    fn any_pin() -> impl Strategy<Value = crate::profile::Fingerprint> {
        "[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]".prop_map(|d| {
            crate::profile::Fingerprint::try_from(format!("pin-sha256:{d}=").as_str()).unwrap()
        })
    }

    fn any_reason() -> impl Strategy<Value = crate::ipc::ExitReason> {
        use crate::ipc::ExitReason;
        prop_oneof![
            Just(ExitReason::AuthFailed),
            Just(ExitReason::CookieRejected),
            Just(ExitReason::UnexpectedPrompt),
            Just(ExitReason::OtpTimeout),
            any_pin().prop_map(|pin| ExitReason::CertUntrusted { pin }),
            any_pin().prop_map(|pin| ExitReason::CertMismatch { pin }),
            any_exit().prop_map(|code_or_signal| ExitReason::Exited { code_or_signal }),
        ]
    }

    fn any_state() -> impl Strategy<Value = TunnelState> {
        prop_oneof![
            Just(TunnelState::Idle {}),
            Just(TunnelState::Disconnecting {}),
            any_profile_id().prop_map(|profile_id| TunnelState::Connecting { profile_id }),
            any_profile_id().prop_map(|profile_id| TunnelState::AwaitingOtp { profile_id }),
            (any_profile_id(), any::<std::net::IpAddr>(), any::<u64>()).prop_map(
                |(profile_id, ip, since)| TunnelState::Connected {
                    profile_id,
                    ip,
                    since
                }
            ),
            (any_profile_id(), any_reason(), any::<u64>(), any::<bool>()).prop_map(
                |(profile_id, reason, at, was_connected)| TunnelState::Exited {
                    profile_id,
                    reason,
                    at,
                    was_connected,
                }
            ),
            (any_profile_id(), any::<u64>())
                .prop_map(|(profile_id, at)| TunnelState::Suspended { profile_id, at }),
        ]
    }

    fn any_tunnel_error() -> impl Strategy<Value = TunnelError> {
        use crate::ipc::UnavailableReason as R;
        prop_oneof![
            Just(TunnelError::AlreadyConnected),
            Just(TunnelError::NotConnected),
            Just(TunnelError::SpawnFailed),
            Just(TunnelError::Busy),
            Just(TunnelError::NotAwaitingOtp),
            Just(TunnelError::KillSwitchFailed),
            proptest::sample::select(vec![
                R::CopyInvalid,
                R::CopyCheckTimeout,
                R::VersionSpawn,
                R::VersionTimeout,
                R::VersionExit,
                R::VersionUnsupported
            ])
            .prop_map(|reason| TunnelError::OpenconnectUnavailable { reason }),
        ]
    }

    fn any_kill_switch() -> impl Strategy<Value = crate::killswitch::KillSwitchStatus> {
        use crate::killswitch::KillSwitchStatus as K;
        proptest::sample::select(vec![K::Active, K::Inactive, K::Degraded])
    }

    fn any_reply() -> impl Strategy<Value = Reply> {
        prop_oneof![
            any::<u32>().prop_map(|protocol_version| Reply::Hello { protocol_version }),
            any_version().prop_map(|helper_version| Reply::Pong { helper_version }),
            proptest::sample::select(IpcError::ALL.to_vec()).prop_map(|code| Reply::Error { code }),
            any_profile_id().prop_map(|profile_id| Reply::Connecting { profile_id }),
            proptest::sample::select(vec![
                Teardown::Clean,
                Teardown::Terminated,
                Teardown::Killed
            ])
            .prop_map(|how| Reply::Disconnected { how }),
            (any_state(), any_kill_switch())
                .prop_map(|(state, kill_switch)| Reply::Status { state, kill_switch }),
            Just(Reply::KillSwitchCleared {}),
            any_kill_switch().prop_map(|kill_switch| Reply::KillSwitchChanged { kill_switch }),
            any_state().prop_map(|state| Reply::StateChanged { state }),
            any_tunnel_error().prop_map(|error| Reply::Refused { error }),
            any_pin().prop_map(|pin| Reply::Fingerprint { pin }),
            proptest::sample::select(ProbeFailure::ALL.to_vec())
                .prop_map(|reason| Reply::ProbeFailed { reason }),
            proptest::sample::select(vec![
                SuspendHow::Hangup,
                SuspendHow::Terminated,
                SuspendHow::Killed
            ])
            .prop_map(|how| Reply::Suspended { how }),
            Just(Reply::Kicked {}),
            (any_profile_id(), "[ -~]{0,79}").prop_map(|(profile_id, l)| Reply::OtpRequested {
                profile_id,
                label: OtpLabel::from_line(format!("{l}:").as_bytes()).unwrap(),
            }),
        ]
    }

    proptest! {
        #[test]
        fn proptest_request_round_trip(request in any_request()) {
            let frame = encode(&request).unwrap();
            let len = crate::ipc::FrameLen::from_header([frame[0], frame[1], frame[2], frame[3]]).unwrap();
            prop_assert_eq!(len.get(), frame.len() - 4);
            prop_assert_eq!(decode_request(body(&frame)), Ok(request));
        }

        #[test]
        fn proptest_reply_round_trip(reply in any_reply()) {
            let frame = encode(&reply).unwrap();
            let len = crate::ipc::FrameLen::from_header([frame[0], frame[1], frame[2], frame[3]]).unwrap();
            prop_assert_eq!(len.get(), frame.len() - 4);
            prop_assert_eq!(decode_reply(body(&frame)), Ok(reply));
        }

        #[test]
        fn proptest_version_display_round_trip(version in any_version()) {
            prop_assert_eq!(version.to_string().parse::<Version>(), Ok(version));
        }
    }

    /// T15 (task 018): `ProvideOtp` decodes only with exactly one valid `code`.
    #[test]
    fn provide_otp_decode() {
        assert_eq!(KNOWN_REQUESTS.len(), 11);
        match decode_request(br#"{"type":"ProvideOtp","code":"123456"}"#) {
            Ok(Request::ProvideOtp { code }) => {
                assert_eq!(secrecy::ExposeSecret::expose_secret(&code), "123456");
            }
            other => panic!("{other:?}"),
        }
        let a65 = "a".repeat(65);
        let bad: Vec<String> = vec![
            r#"{"type":"ProvideOtp"}"#.into(),
            r#"{"type":"ProvideOtp","code":""}"#.into(),
            format!(r#"{{"type":"ProvideOtp","code":"{a65}"}}"#),
            r#"{"type":"ProvideOtp","code":"12 34"}"#.into(),
            r#"{"type":"ProvideOtp","code":"12\r"}"#.into(),
            r#"{"type":"ProvideOtp","code":"12\n"}"#.into(),
            r#"{"type":"ProvideOtp","code":"12\u0000"}"#.into(),
            r#"{"type":"ProvideOtp","code":"12\u00e9"}"#.into(),
            r#"{"type":"ProvideOtp","code":1}"#.into(),
            r#"{"type":"ProvideOtp","code":"123456","field":"x"}"#.into(),
            r#"{"type":"ProvideOtp","code":"123456","stdin":"x"}"#.into(),
            r#"{"type":"ProvideOtp","code":"123456","code":"654321"}"#.into(),
            r#"{"code":"123456","type":"ProvideOtp"}"#.into(),
        ];
        for b in bad {
            let e = decode_request(b.as_bytes());
            assert_eq!(e.as_ref().err(), Some(&IpcError::Malformed), "{b}");
            let frame = encode(&Reply::Error {
                code: IpcError::Malformed,
            })
            .unwrap();
            assert!(!String::from_utf8_lossy(&frame).contains("12 34"));
        }
    }

    /// T17: the task 018 messages' wire shapes.
    #[test]
    fn otp_wire_shapes() {
        let id = ProfileId::parse("3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f").unwrap();
        let label = OtpLabel::from_line(b"Verification code: ").unwrap();
        let code = OtpCode::parse("123456".to_owned().into()).unwrap();
        let cases: [(Vec<u8>, &str); 5] = [
            (
                encode(&Request::ProvideOtp { code }).unwrap(),
                r#"{"type":"ProvideOtp","code":"123456"}"#,
            ),
            (
                encode(&Reply::OtpRequested {
                    profile_id: id,
                    label,
                })
                .unwrap(),
                r#"{"type":"OtpRequested","profile_id":"3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f","label":"Verification code: "}"#,
            ),
            (
                encode(&Reply::StateChanged {
                    state: TunnelState::AwaitingOtp { profile_id: id },
                })
                .unwrap(),
                r#"{"type":"StateChanged","state":{"kind":"AwaitingOtp","profile_id":"3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f"}}"#,
            ),
            (
                encode(&Reply::Refused {
                    error: TunnelError::NotAwaitingOtp,
                })
                .unwrap(),
                r#"{"type":"Refused","error":"NotAwaitingOtp"}"#,
            ),
            (
                encode(&Reply::Status {
                    state: TunnelState::Exited {
                        profile_id: id,
                        reason: crate::ipc::ExitReason::OtpTimeout,
                        at: 1,
                        was_connected: false,
                    },
                    kill_switch: crate::killswitch::KillSwitchStatus::Inactive,
                })
                .unwrap(),
                r#"{"type":"Status","state":{"kind":"Exited","profile_id":"3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f","reason":"OtpTimeout","at":1,"was_connected":false},"kill_switch":"Inactive"}"#,
            ),
        ];
        for (frame, want) in cases {
            assert_eq!(String::from_utf8_lossy(body(&frame)), want);
        }
        // T06: `Debug` of the new messages holds no code or label text.
        let text = format!(
            "{:?} {:?}",
            Request::ProvideOtp {
                code: OtpCode::parse("PLANTED-otp-018".to_owned().into()).unwrap()
            },
            Reply::OtpRequested {
                profile_id: id,
                label: OtpLabel::from_line(b"PLANTED-label-018:").unwrap()
            },
        );
        assert!(!text.contains("PLANTED"), "{text}");
    }

    /// T12 (task 032, AC5): `KillSwitchOff` decodes only bare; every extra field is
    /// `Malformed`; the wire text of its reply, the stream event, `Status` with each kill-switch
    /// value and `Refused { KillSwitchFailed }`; a kill-switch value outside the closed list is
    /// refused on decode.
    #[test]
    fn kill_switch_off_decode() {
        use crate::killswitch::KillSwitchStatus as K;
        assert_eq!(
            decode_request(br#"{"type":"KillSwitchOff"}"#),
            Ok(Request::KillSwitchOff {})
        );
        for body in [
            r#"{"type":"KillSwitchOff","x":1}"#.to_owned(),
            format!(r#"{{"type":"KillSwitchOff","profile_id":"{ID}"}}"#),
            r#"{"type":"KillSwitchOff","kill_switch":false}"#.to_owned(),
            r#"{"type":"KillSwitchOff","token":"1"}"#.to_owned(),
            r#"{"type":"KillSwitchOff","anchor":"com.apple/x"}"#.to_owned(),
            r#"{"type":"KillSwitchOff","kill":null}"#.to_owned(),
            r#"{"KillSwitchOff":{},"type":"KillSwitchOff"}"#.to_owned(),
            r#"{"type":"KillSwitchOff"} "#.to_owned() + "1",
        ] {
            assert_eq!(
                decode_request(body.as_bytes()),
                Err(IpcError::Malformed),
                "{body}"
            );
        }
        assert_eq!(
            String::from_utf8_lossy(body(&encode(&Request::KillSwitchOff {}).unwrap())),
            r#"{"type":"KillSwitchOff"}"#
        );
        let cases: Vec<(Reply, String)> = vec![
            (
                Reply::KillSwitchCleared {},
                r#"{"type":"KillSwitchCleared"}"#.into(),
            ),
            (
                Reply::KillSwitchChanged {
                    kill_switch: K::Active,
                },
                r#"{"type":"KillSwitchChanged","kill_switch":"Active"}"#.into(),
            ),
            (
                Reply::KillSwitchChanged {
                    kill_switch: K::Inactive,
                },
                r#"{"type":"KillSwitchChanged","kill_switch":"Inactive"}"#.into(),
            ),
            (
                Reply::KillSwitchChanged {
                    kill_switch: K::Degraded,
                },
                r#"{"type":"KillSwitchChanged","kill_switch":"Degraded"}"#.into(),
            ),
            (
                Reply::Status {
                    state: TunnelState::Idle {},
                    kill_switch: K::Active,
                },
                r#"{"type":"Status","state":{"kind":"Idle"},"kill_switch":"Active"}"#.into(),
            ),
            (
                Reply::Status {
                    state: TunnelState::Idle {},
                    kill_switch: K::Degraded,
                },
                r#"{"type":"Status","state":{"kind":"Idle"},"kill_switch":"Degraded"}"#.into(),
            ),
            (
                Reply::Refused {
                    error: TunnelError::KillSwitchFailed,
                },
                r#"{"type":"Refused","error":"KillSwitchFailed"}"#.into(),
            ),
        ];
        for (reply, want) in cases {
            let frame = encode(&reply).unwrap();
            assert_eq!(String::from_utf8_lossy(body(&frame)), want);
            assert_eq!(decode_reply(want.as_bytes()), Ok(reply));
        }
        for bad in [
            r#"{"type":"KillSwitchChanged","kill_switch":"Blocked"}"#,
            r#"{"type":"KillSwitchChanged","kill_switch":"degraded"}"#,
            r#"{"type":"KillSwitchChanged","kill_switch":null}"#,
            r#"{"type":"KillSwitchChanged"}"#,
            r#"{"type":"KillSwitchCleared","x":1}"#,
            r#"{"type":"Status","state":{"kind":"Idle"}}"#,
            r#"{"type":"Status","state":{"kind":"Idle"},"kill_switch":"Blocked"}"#,
        ] {
            assert_eq!(
                decode_reply(bad.as_bytes()),
                Err(IpcError::Malformed),
                "{bad}"
            );
        }
    }
}
