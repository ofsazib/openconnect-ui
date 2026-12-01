//! The Profile: its id, its raw input and its validated fields.

use std::fmt;

use uuid::{Uuid, Variant};

use super::auth::{Auth, ConnectKind, connect_kind};
use super::dns::{Dns, DnsInput};
use super::field::{Field, FieldError, Reason};
use super::options::{Fingerprint, ProfileOptions, ReconnectTimeout};
use super::protocol::Protocol;
use super::routing::{Routing, RoutingInput};
use super::server_url::ServerUrl;
use super::text::{AuthGroup, ProfileName, Username};

/// A Profile's id: a UUID v4 (RFC 4122 variant), written in the canonical lowercase hyphenated
/// form. Assigned on add and duplicate; update never changes it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProfileId(Uuid);

impl ProfileId {
    /// A fresh random v4 id.
    #[must_use]
    pub fn new_v4() -> Self {
        Self(Uuid::new_v4())
    }

    /// Parses the canonical form only: 36 chars, lowercase hyphenated, version 4, RFC 4122
    /// variant.
    ///
    /// # Errors
    ///
    /// `id` / `BadFormat` for anything else (braced, simple, URN, uppercase, other versions or
    /// variants).
    pub fn parse(value: &str) -> Result<Self, FieldError> {
        let bad = FieldError::new(Field::Id, Reason::BadFormat);
        let id = Uuid::parse_str(value).map_err(|_| bad)?;
        if id.get_version_num() != 4
            || id.get_variant() != Variant::RFC4122
            || id.hyphenated().to_string() != value
        {
            return Err(bad);
        }
        Ok(Self(id))
    }

    /// The UUID.
    #[must_use]
    pub const fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for ProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0.hyphenated(), f)
    }
}

impl fmt::Debug for ProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ProfileId({self})")
    }
}

/// Written as its canonical string; read only through [`ProfileId::parse`].
impl serde::Serialize for ProfileId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for ProfileId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl serde::de::Visitor<'_> for V {
            type Value = ProfileId;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a canonical v4 UUID")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<ProfileId, E> {
                ProfileId::parse(v).map_err(|_| E::custom("bad profile id"))
            }
        }
        deserializer.deserialize_str(V)
    }
}

/// Raw, unvalidated Profile values, as typed in a form or read from `profiles.toml`.
/// [`ProfileFields::parse`] is the one validation path for both. `Debug` redacts `name`,
/// `server_url`, `username` and `auth_group`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProfileInput {
    /// `name`.
    pub name: String,
    /// `server_url`.
    pub server_url: String,
    /// `protocol`; `None` is `anyconnect`.
    pub protocol: Option<String>,
    /// `username`.
    pub username: String,
    /// `auth_group`; `None` is no auth group.
    pub auth_group: Option<String>,
    /// `reconnect_timeout_secs`.
    pub reconnect_timeout_secs: Option<i64>,
    /// `server_fingerprint`.
    pub server_fingerprint: Option<String>,
    /// `auth` (task 020); `None` is `password`.
    pub auth: Option<String>,
    /// `routing` (task 025); the default is `server` mode with empty lists.
    pub routing: RoutingInput,
    /// `dns` (task 026); the default is `server` mode with empty lists.
    pub dns: DnsInput,
    /// `kill_switch` (task 032); the default is off.
    pub kill_switch: bool,
    /// `allow_lan` (task 032); the default is off.
    pub allow_lan: bool,
}

impl fmt::Debug for ProfileInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProfileInput")
            .field("name", &"<redacted>")
            .field("server_url", &"<redacted>")
            .field("protocol", &self.protocol)
            .field("username", &"<redacted>")
            .field(
                "auth_group",
                &self.auth_group.as_ref().map(|_| "<redacted>"),
            )
            .field("reconnect_timeout_secs", &self.reconnect_timeout_secs)
            .field("server_fingerprint", &self.server_fingerprint)
            .field("auth", &self.auth)
            .field("routing", &self.routing)
            .field("dns", &self.dns)
            .field("kill_switch", &self.kill_switch)
            .field("allow_lan", &self.allow_lan)
            .finish()
    }
}

/// A Profile's validated fields (everything but its id).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileFields {
    name: ProfileName,
    server_url: ServerUrl,
    protocol: Protocol,
    username: Username,
    auth_group: Option<AuthGroup>,
    options: ProfileOptions,
    server_fingerprint: Option<Fingerprint>,
    auth: Auth,
    routing: Routing,
    dns: Dns,
    kill_switch: bool,
    allow_lan: bool,
}

impl ProfileFields {
    /// Validates every field of `input`, in the order of the file's keys (`auth` right after
    /// `protocol`, then `routing` through [`Routing::parse`], `dns` last through [`Dns::parse`]);
    /// the first refusal is returned. `auth = sso` with a protocol other than
    /// `anyconnect` is refused as `auth` / `NotSupported` (task 020).
    ///
    /// # Errors
    ///
    /// The [`FieldError`] of the first refused field.
    pub fn parse(input: &ProfileInput) -> Result<Self, FieldError> {
        let name = ProfileName::try_from(input.name.as_str())?;
        let server_url = ServerUrl::try_from(input.server_url.as_str())?;
        let protocol = input
            .protocol
            .as_deref()
            .map_or(Ok(Protocol::default()), Protocol::try_from)?;
        let auth = input
            .auth
            .as_deref()
            .map_or(Ok(Auth::default()), Auth::try_from)?;
        match connect_kind(auth, protocol) {
            ConnectKind::Password | ConnectKind::Sso => {}
            ConnectKind::Refused => {
                return Err(FieldError::new(Field::Auth, Reason::NotSupported));
            }
        }
        Ok(Self {
            name,
            server_url,
            protocol,
            username: Username::try_from(input.username.as_str())?,
            auth_group: input
                .auth_group
                .as_deref()
                .map(AuthGroup::try_from)
                .transpose()?,
            options: ProfileOptions {
                reconnect_timeout_secs: input
                    .reconnect_timeout_secs
                    .map(ReconnectTimeout::try_from)
                    .transpose()?,
            },
            server_fingerprint: input
                .server_fingerprint
                .as_deref()
                .map(Fingerprint::try_from)
                .transpose()?,
            auth,
            routing: Routing::parse(&input.routing)?,
            dns: Dns::parse(&input.dns)?,
            kill_switch: input.kill_switch,
            allow_lan: input.allow_lan,
        })
    }

    /// The same fields with `auth` set and no check against the protocol: builds the shape
    /// [`ProfileFields::parse`] refuses (`sso` with a protocol other than `anyconnect`), for the
    /// tests of the code that must refuse it. Only with the dev-only feature `test-builders`.
    #[cfg(any(test, feature = "test-builders"))]
    #[must_use]
    pub fn with_auth_unchecked(&self, auth: Auth) -> Self {
        Self {
            auth,
            ..self.clone()
        }
    }

    /// The same fields with another name.
    #[must_use]
    pub(crate) fn with_name(&self, name: ProfileName) -> Self {
        Self {
            name,
            ..self.clone()
        }
    }

    /// `name`.
    #[must_use]
    pub const fn name(&self) -> &ProfileName {
        &self.name
    }
    /// `server_url`.
    #[must_use]
    pub const fn server_url(&self) -> &ServerUrl {
        &self.server_url
    }
    /// `protocol`.
    #[must_use]
    pub const fn protocol(&self) -> Protocol {
        self.protocol
    }
    /// `username`.
    #[must_use]
    pub const fn username(&self) -> &Username {
        &self.username
    }
    /// `auth_group`.
    #[must_use]
    pub const fn auth_group(&self) -> Option<&AuthGroup> {
        self.auth_group.as_ref()
    }
    /// The options group.
    #[must_use]
    pub const fn options(&self) -> &ProfileOptions {
        &self.options
    }
    /// `server_fingerprint`.
    #[must_use]
    pub const fn server_fingerprint(&self) -> Option<&Fingerprint> {
        self.server_fingerprint.as_ref()
    }
    /// `auth` (task 020).
    #[must_use]
    pub const fn auth(&self) -> Auth {
        self.auth
    }

    /// `routing` (task 025).
    #[must_use]
    pub const fn routing(&self) -> &Routing {
        &self.routing
    }

    /// `dns` (task 026).
    #[must_use]
    pub const fn dns(&self) -> &Dns {
        &self.dns
    }

    /// `kill_switch` (task 032): pf rules block traffic outside the Tunnel while this Profile
    /// is meant to be connected.
    #[must_use]
    pub const fn kill_switch(&self) -> bool {
        self.kill_switch
    }

    /// `allow_lan` (task 032): local subnets pass while the kill switch blocks.
    #[must_use]
    pub const fn allow_lan(&self) -> bool {
        self.allow_lan
    }

    /// The fields back as raw input (what the codec writes).
    #[must_use]
    pub fn to_input(&self) -> ProfileInput {
        ProfileInput {
            name: self.name.as_str().to_owned(),
            server_url: self.server_url.as_str().to_owned(),
            protocol: Some(self.protocol.as_str().to_owned()),
            username: self.username.as_str().to_owned(),
            auth_group: self.auth_group.as_ref().map(|g| g.as_str().to_owned()),
            reconnect_timeout_secs: self
                .options
                .reconnect_timeout_secs
                .map(|t| i64::from(t.secs())),
            server_fingerprint: self
                .server_fingerprint
                .as_ref()
                .map(|f| f.as_str().to_owned()),
            auth: Some(self.auth.as_str().to_owned()),
            routing: self.routing.to_input(),
            dns: self.dns.to_input(),
            kill_switch: self.kill_switch,
            allow_lan: self.allow_lan,
        }
    }
}

/// One saved VPN endpoint: an id and its validated fields.
#[derive(Clone, PartialEq, Eq)]
pub struct Profile {
    id: ProfileId,
    fields: ProfileFields,
}

impl Profile {
    /// A Profile from its parts.
    #[must_use]
    pub const fn new(id: ProfileId, fields: ProfileFields) -> Self {
        Self { id, fields }
    }
    /// The id.
    #[must_use]
    pub const fn id(&self) -> ProfileId {
        self.id
    }
    /// The fields.
    #[must_use]
    pub const fn fields(&self) -> &ProfileFields {
        &self.fields
    }
}

/// A [`Profile`] whose Server fingerprint is stored (task 013): by construction, the only way to
/// get one is [`PinnedProfile::try_from`], which refuses a Profile without a pin. The Agent's
/// `Connect` senders take this type, so openconnect always gets `--servercert`.
///
/// ```compile_fail
/// // The field is private: a pinless Profile can't be wrapped by hand.
/// fn wrap(p: ocui_core::profile::Profile) -> ocui_core::profile::PinnedProfile {
///     ocui_core::profile::PinnedProfile(p, todo!())
/// }
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct PinnedProfile(Profile, Fingerprint);

impl PinnedProfile {
    /// The Profile.
    #[must_use]
    pub const fn profile(&self) -> &Profile {
        &self.0
    }

    /// The stored pin (the Profile's `server_fingerprint`).
    #[must_use]
    pub const fn pin(&self) -> &Fingerprint {
        &self.1
    }

    /// The Profile, by value.
    #[must_use]
    pub fn into_profile(self) -> Profile {
        self.0
    }
}

impl TryFrom<Profile> for PinnedProfile {
    /// The Profile, handed back: it has no stored pin.
    type Error = Profile;

    fn try_from(profile: Profile) -> Result<Self, Profile> {
        match profile.fields.server_fingerprint().cloned() {
            Some(pin) => Ok(Self(profile, pin)),
            None => Err(profile),
        }
    }
}

/// A [`PinnedProfile`] whose `auth` is `sso` and whose protocol is `anyconnect` (task 020): by
/// construction, the only way to get one is [`SsoProfile::try_from`], which passes exactly
/// [`ConnectKind::Sso`] of [`connect_kind`]. The Agent's sign-in takes this type, so its
/// `--authenticate` argv is built only for such a Profile.
///
/// ```compile_fail
/// // The field is private: a password Profile can't be wrapped by hand.
/// fn wrap(p: ocui_core::profile::PinnedProfile) -> ocui_core::profile::SsoProfile {
///     ocui_core::profile::SsoProfile(p)
/// }
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct SsoProfile(PinnedProfile);

impl SsoProfile {
    /// The pinned Profile.
    #[must_use]
    pub const fn pinned(&self) -> &PinnedProfile {
        &self.0
    }

    /// The pinned Profile, by value.
    #[must_use]
    pub fn into_pinned(self) -> PinnedProfile {
        self.0
    }
}

impl TryFrom<PinnedProfile> for SsoProfile {
    /// The pinned Profile, handed back: it is not an `sso` + `anyconnect` Profile.
    type Error = PinnedProfile;

    fn try_from(pinned: PinnedProfile) -> Result<Self, PinnedProfile> {
        let f = pinned.profile().fields();
        match connect_kind(f.auth(), f.protocol()) {
            ConnectKind::Sso => Ok(Self(pinned)),
            ConnectKind::Password | ConnectKind::Refused => Err(pinned),
        }
    }
}

impl fmt::Debug for SsoProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SsoProfile({})", self.0.profile().id())
    }
}

impl fmt::Debug for PinnedProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PinnedProfile({})", self.0.id)
    }
}

impl fmt::Debug for Profile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Profile({})", self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const MARKERS: [&str; 4] = ["MARKERHOST", "markeruser", "MarkerGroup", "MarkerName"];

    fn marked() -> ProfileInput {
        ProfileInput {
            name: "MarkerName".into(),
            server_url: "https://markerhost.example".into(),
            protocol: None,
            username: "markeruser".into(),
            auth_group: Some("MarkerGroup".into()),
            reconnect_timeout_secs: Some(30),
            server_fingerprint: None,
            auth: None,
            routing: crate::profile::RoutingInput::default(),
            // Task 026 (T6): a search domain holding a marker; `Debug` prints counts only.
            dns: DnsInput {
                mode: Some("custom".into()),
                servers: vec!["9.9.9.9".into()],
                search_domains: vec!["markerhost.example".into()],
            },
            allow_lan: false,
            kill_switch: false,
        }
    }

    /// T31 (task 026): `to_input` carries `dns`, and parsing it gives the same fields.
    #[test]
    fn to_input_round_trips_dns() {
        let fields = ProfileFields::parse(&marked()).unwrap();
        let input = fields.to_input();
        assert_eq!(input.dns, marked().dns);
        assert_eq!(ProfileFields::parse(&input).unwrap(), fields);
        assert_eq!(fields.dns().servers().len(), 1);
    }

    fn assert_no_markers(text: &str) {
        for m in MARKERS {
            assert!(
                !text.to_lowercase().contains(&m.to_lowercase()),
                "{m} in {text}"
            );
        }
    }

    #[test]
    fn debug_redacts_personal_fields() {
        let input = marked();
        let fields = ProfileFields::parse(&input).unwrap();
        let id = ProfileId::new_v4();
        let p = Profile::new(id, fields.clone());
        assert_no_markers(&format!("{input:?}"));
        assert_no_markers(&format!("{fields:?}"));
        let dbg = format!("{p:?}");
        assert_no_markers(&dbg);
        assert!(dbg.contains(&id.to_string()));
        assert_no_markers(&format!("{:?}", fields.name()));
        assert_no_markers(&format!("{:?}", fields.server_url()));
        assert_no_markers(&format!("{:?}", fields.username()));
        assert_no_markers(&format!("{:?}", fields.auth_group()));
    }

    #[test]
    fn parse_reports_the_first_bad_field() {
        let mut input = marked();
        input.username = "-x".into();
        assert_eq!(
            ProfileFields::parse(&input),
            Err(FieldError::new(Field::Username, Reason::LeadingDash))
        );
        input.username = "u".into();
        input.reconnect_timeout_secs = Some(9);
        assert_eq!(
            ProfileFields::parse(&input),
            Err(FieldError::new(
                Field::ReconnectTimeoutSecs,
                Reason::OutOfRange
            ))
        );
        input.reconnect_timeout_secs = None;
        input.protocol = Some("openvpn".into());
        assert_eq!(
            ProfileFields::parse(&input).unwrap_err().field,
            Field::Protocol
        );
    }

    /// T6 (AC2, task 020): `sso` with each non-AnyConnect protocol is refused as `auth` /
    /// `NotSupported`; with `anyconnect` it parses; `auth` round-trips through the input.
    #[test]
    fn sso_needs_anyconnect() {
        let mut input = marked();
        input.auth = Some("sso".into());
        assert_eq!(ProfileFields::parse(&input).unwrap().auth(), Auth::Sso);
        for p in ["gp", "pulse", "nc", "f5", "fortinet", "array"] {
            input.protocol = Some(p.into());
            assert_eq!(
                ProfileFields::parse(&input),
                Err(FieldError::new(Field::Auth, Reason::NotSupported)),
                "{p}"
            );
        }
        input.protocol = Some("anyconnect".into());
        let f = ProfileFields::parse(&input).unwrap();
        assert_eq!(f.to_input().auth.as_deref(), Some("sso"));
        assert_eq!(
            ProfileFields::parse(&marked()).unwrap().auth(),
            Auth::Password
        );
    }

    #[test]
    fn fields_round_trip_through_input() {
        let fields = ProfileFields::parse(&marked()).unwrap();
        assert_eq!(ProfileFields::parse(&fields.to_input()).unwrap(), fields);
    }

    #[test]
    fn ids_are_canonical_v4() {
        let id = ProfileId::new_v4();
        assert_eq!(id.uuid().get_version_num(), 4);
        assert_eq!(ProfileId::parse(&id.to_string()), Ok(id));
        let v4 = "3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f";
        assert!(ProfileId::parse(v4).is_ok());
        for bad in [
            "x",
            "",
            "3F2B8C1E-9A4D-4B6E-8F10-2A3B4C5D6E7F", // uppercase
            "{3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f}", // braced
            "3f2b8c1e9a4d4b6e8f102a3b4c5d6e7f",     // simple
            "urn:uuid:3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f",
            "3f2b8c1e-9a4d-1b6e-8f10-2a3b4c5d6e7f", // v1
            "3f2b8c1e-9a4d-7b6e-8f10-2a3b4c5d6e7f", // v7
            "3f2b8c1e-9a4d-4b6e-0f10-2a3b4c5d6e7f", // NCS variant
            "3f2b8c1e-9a4d-4b6e-cf10-2a3b4c5d6e7f", // Microsoft variant
        ] {
            assert_eq!(
                ProfileId::parse(bad),
                Err(FieldError::new(Field::Id, Reason::BadFormat)),
                "{bad}"
            );
        }
    }

    /// Task 013 T12: a `PinnedProfile` exists only for a Profile with a stored pin.
    #[test]
    fn pinned_profile_only_with_a_pin() {
        const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
        let id = ProfileId::new_v4();
        let mut input = marked();
        let pinless = Profile::new(id, ProfileFields::parse(&input).unwrap());
        assert_eq!(PinnedProfile::try_from(pinless.clone()), Err(pinless));
        input.server_fingerprint = Some(PIN.into());
        let pinned = Profile::new(id, ProfileFields::parse(&input).unwrap());
        let p = PinnedProfile::try_from(pinned.clone()).unwrap();
        assert_eq!(p.pin().as_str(), PIN);
        assert_eq!(p.profile(), &pinned);
        assert_eq!(format!("{p:?}"), format!("PinnedProfile({id})"));
        assert_eq!(p.into_profile(), pinned);
    }
}
