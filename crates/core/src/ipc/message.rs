//! The messages of the protocol and their decoders.
//!
//! Every variant of [`Request`] and [`Reply`] is a struct variant (a field-less command is written
//! `Ping {}`): serde applies `deny_unknown_fields` to struct variants of an internally-tagged enum,
//! but not to unit variants, so a unit variant would accept `{"type":"Ping","x":1}`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::IpcError;

/// The `type` names of [`Request`], used to tell an unknown command from a malformed frame.
pub const KNOWN_REQUESTS: [&str; 2] = ["Hello", "Ping"];

/// A message from the Agent to the Helper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Request {
    /// The first message of a connection.
    Hello {
        /// The protocol version the Agent speaks.
        protocol_version: u32,
    },
    /// Asks the Helper for its version.
    Ping {},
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
/// whose `type` is a string outside [`KNOWN_REQUESTS`] is [`IpcError::UnknownCommand`]; every
/// other body is [`IpcError::Malformed`]. The peer's text is never copied into the error.
///
/// # Errors
/// [`IpcError::UnknownCommand`] or [`IpcError::Malformed`] as above.
pub fn decode_request(body: &[u8]) -> Result<Request, IpcError> {
    serde_json::from_slice::<Request>(body).map_err(|_| classify_refused(body))
}

fn classify_refused(body: &[u8]) -> IpcError {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_slice::<serde_json::Value>(body)
    else {
        return IpcError::Malformed;
    };
    match map.get("type") {
        Some(serde_json::Value::String(kind)) if !KNOWN_REQUESTS.contains(&kind.as_str()) => {
            IpcError::UnknownCommand
        }
        _ => IpcError::Malformed,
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
        let ok: [(&[u8], Request); 2] = [
            (br#"{"type":"Ping"}"#, Request::Ping {}),
            (
                br#"{"type":"Hello","protocol_version":1}"#,
                Request::Hello {
                    protocol_version: 1,
                },
            ),
        ];
        for (input, want) in ok {
            assert_eq!(
                decode_request(input),
                Ok(want),
                "{}",
                String::from_utf8_lossy(input)
            );
        }
        let malformed: [&[u8]; 20] = [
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
        let unknown: [&[u8]; 4] = [
            br#"{"type":"Connect"}"#,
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

    fn any_version() -> impl Strategy<Value = Version> {
        (any::<u32>(), any::<u32>(), any::<u32>()).prop_map(|(major, minor, patch)| Version {
            major,
            minor,
            patch,
        })
    }

    fn any_request() -> impl Strategy<Value = Request> {
        prop_oneof![
            any::<u32>().prop_map(|protocol_version| Request::Hello { protocol_version }),
            Just(Request::Ping {}),
        ]
    }

    fn any_reply() -> impl Strategy<Value = Reply> {
        prop_oneof![
            any::<u32>().prop_map(|protocol_version| Reply::Hello { protocol_version }),
            any_version().prop_map(|helper_version| Reply::Pong { helper_version }),
            proptest::sample::select(IpcError::ALL.to_vec()).prop_map(|code| Reply::Error { code }),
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
}
