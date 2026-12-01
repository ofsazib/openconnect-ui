//! The VPN protocol: the closed list openconnect supports (spec §Users and scope).

use super::field::{Field, FieldError, Reason};

/// openconnect's `--protocol` value (closed list); [`Protocol::Anyconnect`] is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Protocol {
    /// `anyconnect` (Cisco `AnyConnect` / ocserv).
    #[default]
    Anyconnect,
    /// `gp` (`GlobalProtect`).
    Gp,
    /// `pulse` (Pulse / Ivanti).
    Pulse,
    /// `nc` (Juniper Network Connect).
    Nc,
    /// `f5`.
    F5,
    /// `fortinet`.
    Fortinet,
    /// `array`.
    Array,
}

impl Protocol {
    /// Every protocol, in the order of the closed list.
    pub const ALL: [Self; 7] = [
        Self::Anyconnect,
        Self::Gp,
        Self::Pulse,
        Self::Nc,
        Self::F5,
        Self::Fortinet,
        Self::Array,
    ];

    /// The value as written in `profiles.toml` and passed to openconnect.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Anyconnect => "anyconnect",
            Self::Gp => "gp",
            Self::Pulse => "pulse",
            Self::Nc => "nc",
            Self::F5 => "f5",
            Self::Fortinet => "fortinet",
            Self::Array => "array",
        }
    }
}

impl TryFrom<&str> for Protocol {
    type Error = FieldError;

    /// Exact, case-sensitive match against the closed list; anything else is `NotInList`.
    fn try_from(value: &str) -> Result<Self, FieldError> {
        Self::ALL
            .into_iter()
            .find(|p| p.as_str() == value)
            .ok_or(FieldError::new(Field::Protocol, Reason::NotInList))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::test_shapes::REFUSED_PROTOCOLS;

    #[test]
    fn protocol_closed_list() {
        for (s, p) in [
            ("anyconnect", Protocol::Anyconnect),
            ("gp", Protocol::Gp),
            ("pulse", Protocol::Pulse),
            ("nc", Protocol::Nc),
            ("f5", Protocol::F5),
            ("fortinet", Protocol::Fortinet),
            ("array", Protocol::Array),
        ] {
            assert_eq!(Protocol::try_from(s), Ok(p));
            assert_eq!(p.as_str(), s);
        }
        for bad in REFUSED_PROTOCOLS {
            assert_eq!(
                Protocol::try_from(bad),
                Err(FieldError::new(Field::Protocol, Reason::NotInList)),
                "{bad}"
            );
        }
        assert_eq!(Protocol::default(), Protocol::Anyconnect);
    }
}
