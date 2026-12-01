//! The Profile options: `reconnect_timeout_secs` and the Server fingerprint.

use std::fmt;

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};

use super::field::{Field, FieldError, Reason};

/// openconnect's `--reconnect-timeout`, in seconds: 10..=3600.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReconnectTimeout(u16);

impl ReconnectTimeout {
    /// Smallest allowed value.
    pub const MIN: i64 = 10;
    /// Largest allowed value.
    pub const MAX: i64 = 3600;

    /// The value in seconds.
    #[must_use]
    pub const fn secs(self) -> u16 {
        self.0
    }
}

impl TryFrom<i64> for ReconnectTimeout {
    type Error = FieldError;

    fn try_from(value: i64) -> Result<Self, FieldError> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            u16::try_from(value)
                .map(Self)
                .map_err(|_| FieldError::new(Field::ReconnectTimeoutSecs, Reason::OutOfRange))
        } else {
            Err(FieldError::new(
                Field::ReconnectTimeoutSecs,
                Reason::OutOfRange,
            ))
        }
    }
}

/// The options group of a Profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ProfileOptions {
    /// `reconnect_timeout_secs`, when set.
    pub reconnect_timeout_secs: Option<ReconnectTimeout>,
}

/// The Server fingerprint: openconnect's public-key pin, `pin-sha256:` followed by the canonical
/// standard-base64 encoding of 32 bytes (43 characters of `A-Za-z0-9+/` and `=`; the 43rd
/// character's 6-bit value is a multiple of 4).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Fingerprint(String);

/// The prefix openconnect prints before a public-key pin.
pub const PIN_PREFIX: &str = "pin-sha256:";

fn b64_value(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

impl Fingerprint {
    /// The pin as stored.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<&str> for Fingerprint {
    type Error = FieldError;

    fn try_from(value: &str) -> Result<Self, FieldError> {
        let bad = || FieldError::new(Field::ServerFingerprint, Reason::BadFormat);
        let body = value.strip_prefix(PIN_PREFIX).ok_or_else(bad)?.as_bytes();
        let [data @ .., b'='] = body else {
            return Err(bad());
        };
        if data.len() != 43 {
            return Err(bad());
        }
        let mut last = 0;
        for &b in data {
            last = b64_value(b).ok_or_else(bad)?;
        }
        if last % 4 != 0 {
            return Err(bad());
        }
        Ok(Self(value.to_owned()))
    }
}

/// Written as its string (`"pin-sha256:…="`).
impl Serialize for Fingerprint {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

/// Read through [`Fingerprint::try_from`]: a string 001's pin rule refuses is a decode error
/// that holds no part of the input.
impl<'de> Deserialize<'de> for Fingerprint {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(d)?;
        Fingerprint::try_from(raw.as_str())
            .map_err(|_| de::Error::custom("not a pin-sha256 Server fingerprint"))
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fingerprint({})", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::test_shapes::{fingerprint_data, refused_fingerprints};

    #[test]
    fn reconnect_timeout_boundaries() {
        for ok in [10, 3600] {
            assert_eq!(
                ReconnectTimeout::try_from(ok).unwrap().secs(),
                u16::try_from(ok).unwrap()
            );
        }
        for bad in [9, 3601, 0, -1, i64::MAX, i64::MIN] {
            assert_eq!(
                ReconnectTimeout::try_from(bad),
                Err(FieldError::new(
                    Field::ReconnectTimeoutSecs,
                    Reason::OutOfRange
                )),
                "{bad}"
            );
        }
    }

    #[test]
    fn fingerprint_serde_round_trip_and_refusals() {
        let valid = format!("{PIN_PREFIX}{}=", fingerprint_data());
        let fp = Fingerprint::try_from(valid.as_str()).unwrap();
        let json = serde_json::to_string(&fp).unwrap();
        assert_eq!(json, format!("\"{valid}\""));
        assert_eq!(serde_json::from_str::<Fingerprint>(&json).unwrap(), fp);
        for bad in refused_fingerprints() {
            let err = serde_json::from_str::<Fingerprint>(&serde_json::to_string(&bad).unwrap())
                .unwrap_err()
                .to_string();
            assert!(err.contains("not a pin-sha256"), "{bad}: {err}");
            if !bad.is_empty() && bad != PIN_PREFIX {
                assert!(!err.contains(&bad), "{err}");
            }
        }
        assert!(serde_json::from_str::<Fingerprint>("7").is_err());
    }

    #[test]
    fn fingerprint_shapes() {
        let data = fingerprint_data();
        let valid = format!("{PIN_PREFIX}{data}=");
        assert_eq!(
            Fingerprint::try_from(valid.as_str()).unwrap().as_str(),
            valid
        );
        // 43rd char value a multiple of 4: A(0), E(4), w(48), 0(52), 4(56), 8(60).
        for last in ['E', 'w', '0', '4', '8'] {
            let v = format!("{PIN_PREFIX}{}{last}=", &data[..42]);
            assert!(Fingerprint::try_from(v.as_str()).is_ok(), "{v}");
        }
        for b in refused_fingerprints() {
            assert_eq!(
                Fingerprint::try_from(b.as_str()),
                Err(FieldError::new(Field::ServerFingerprint, Reason::BadFormat)),
                "{b}"
            );
        }
    }
}
