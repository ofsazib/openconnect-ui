//! How a Profile signs in (task 020): `auth = "password" | "sso"`, and which connect path a
//! Profile takes ([`connect_kind`]).

use super::field::{Field, FieldError, Reason};
use super::protocol::Protocol;

/// A Profile's sign-in method (closed list). `password` is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Auth {
    /// The VPN password (with Remember password and the code prompt).
    #[default]
    Password,
    /// Single sign-on in the user's default browser (`openconnect --authenticate
    /// --external-browser`, run by the Agent as the user). Valid only with `anyconnect`.
    Sso,
}

impl Auth {
    /// Every value, in the order of the closed list.
    pub const ALL: [Self; 2] = [Self::Password, Self::Sso];

    /// The value as written in `profiles.toml`: `password` or `sso`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Sso => "sso",
        }
    }
}

impl TryFrom<&str> for Auth {
    type Error = FieldError;

    /// Exact, case-sensitive match against `password` and `sso`; anything else is `NotInList`.
    fn try_from(value: &str) -> Result<Self, FieldError> {
        Self::ALL
            .into_iter()
            .find(|a| a.as_str() == value)
            .ok_or(FieldError::new(Field::Auth, Reason::NotInList))
    }
}

/// Which connect path a Profile takes (closed list; [`connect_kind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectKind {
    /// The password Connect (009 / 012).
    Password,
    /// The browser sign-in, then a cookie Connect (task 020).
    Sso,
    /// Neither: an `sso` Profile with a protocol other than `anyconnect` (001's parse refuses
    /// it, so a parsed Profile never gets here).
    Refused,
}

/// The connect path of `auth` with `protocol`, by this closed table: `Password` with any
/// protocol → [`ConnectKind::Password`]; `Sso` with `Anyconnect` → [`ConnectKind::Sso`]; `Sso`
/// with any other protocol → [`ConnectKind::Refused`].
#[must_use]
pub const fn connect_kind(auth: Auth, protocol: Protocol) -> ConnectKind {
    match (auth, protocol) {
        (Auth::Password, _) => ConnectKind::Password,
        (Auth::Sso, Protocol::Anyconnect) => ConnectKind::Sso,
        (
            Auth::Sso,
            Protocol::Gp
            | Protocol::Pulse
            | Protocol::Nc
            | Protocol::F5
            | Protocol::Fortinet
            | Protocol::Array,
        ) => ConnectKind::Refused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_closed_list() {
        assert_eq!(Auth::try_from("password"), Ok(Auth::Password));
        assert_eq!(Auth::try_from("sso"), Ok(Auth::Sso));
        for bad in ["", "SSO", "Password", "oidc", " sso", "sso ", "saml"] {
            assert_eq!(
                Auth::try_from(bad),
                Err(FieldError::new(Field::Auth, Reason::NotInList)),
                "{bad}"
            );
        }
        assert_eq!(Auth::default(), Auth::Password);
    }

    /// T35a: all 14 `(Auth, Protocol)` pairs.
    #[test]
    fn connect_kind_table() {
        for p in Protocol::ALL {
            assert_eq!(
                connect_kind(Auth::Password, p),
                ConnectKind::Password,
                "{p:?}"
            );
            let want = if p == Protocol::Anyconnect {
                ConnectKind::Sso
            } else {
                ConnectKind::Refused
            };
            assert_eq!(connect_kind(Auth::Sso, p), want, "{p:?}");
        }
    }
}
