//! The `ocui` ⇄ Agent control protocol (task 036): the messages the command-line companion and
//! the Agent's control socket exchange.
//!
//! Wire format: the Helper IPC's frames ([`crate::ipc::frame`]: a 4-byte big-endian length
//! `1..=`[`MAX_FRAME_LEN`](crate::ipc::MAX_FRAME_LEN), then one JSON object tagged by `type`),
//! with unknown fields refused and only the canonical form accepted (`canonical`: the exact
//! JSON the decoded message encodes to). Requests (closed list, [`KNOWN_CONTROL_REQUESTS`]): `Hello`
//! first, then exactly one of `List {}`, `Connect { profile }`, `Disconnect {}` and
//! `Activate { what }` (task 037; answered `Activated {}`) ([`session::ControlSession`]). Replies: [`ControlReply`]; a protocol refusal is
//! [`ControlReply::Error`], after which the Agent closes the connection.
//!
//! No message has a field of a secret type: the control socket carries Profile ids, names,
//! server hosts, IP addresses and short status texts only. `schema_tests` checks it: the JSON
//! keys of the samples are a closed set (T-SC1); the samples reach exactly a closed table of Rust
//! types (by full path) and meet every variant serde's derived `Deserialize` lists for each enum
//! (T-SC3); each table row derives both traits, carries only allow-listed serde attributes
//! (`tag = "type"`, `deny_unknown_fields`) and declares exactly the variants serde lists (T-SC3).
//! A source check of this file (T-SC7) refuses a top-level or inline-module struct, enum or
//! union whose `#[derive(…)]` attribute (path spelled `derive`) names `Serialize` or
//! `Deserialize` (by last path segment) and that is neither a table row nor one of three
//! `String` newtypes (`try_from`/`into = "String"` only), and an `impl` of a trait whose last
//! path segment is `Serialize` or `Deserialize`. It reads nothing else (no name resolution, no
//! nested items, no `cfg_attr`), so everything else passes it, for example (T-SC7c): an impl of
//! a `use … as` alias of a serde trait, an impl inside a `const _` block or a `fn` body, a serde
//! type defined by `macro_rules!`, derives written by an alias, a derive inside `cfg_attr`, and
//! an impl inside a `static`, a trait or impl body, or another macro's input. Not checked (Known
//! limit 14): values (a name, reason text, host, id, address or version is data, not a key), the
//! source of a type outside this file that serializes as a string or number (`ProfileId`,
//! `IpAddr`), and every shape that source check does not read. The boundary at run time is
//! strict parsing on both sides: serde with `deny_unknown_fields`, the canonical form only
//! (`canonical`), unknown messages refused,
//! frames of at most 64 KiB.

pub mod accept;
pub mod install;
pub mod session;
pub mod watch;

#[cfg(test)]
mod schema_tests;
#[cfg(test)]
mod tests;

use std::fmt;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::profile::{ProfileId, ProfileName};

/// The control protocol version `Hello` carries.
pub const CONTROL_PROTOCOL_VERSION: u32 = 1;

/// The control socket's file name in the Agent's data directory
/// (`~/Library/Application Support/<bundle id>/`).
pub const CONTROL_SOCKET_NAME: &str = "agent.sock";

/// The longest socket path a Unix socket address holds on macOS (`sun_path` is 104 bytes with
/// its terminating NUL).
pub const MAX_SOCKET_PATH: usize = 103;

/// The most chars of a [`ReasonText`].
pub const MAX_REASON_CHARS: usize = 256;

/// The most chars of a [`HostText`].
pub const MAX_HOST_CHARS: usize = 255;

/// The `type` names of [`ControlRequest`] (closed list), used to tell an unknown message from a
/// malformed one.
pub const KNOWN_CONTROL_REQUESTS: [&str; 5] =
    ["Hello", "List", "Connect", "Disconnect", "Activate"];

/// A Profile name on the control socket: [`ProfileName`]'s rule (1–64 chars, no control
/// character), checked when it is read.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ControlName(ProfileName);

impl ControlName {
    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// The name as a [`ProfileName`].
    #[must_use]
    pub const fn name(&self) -> &ProfileName {
        &self.0
    }

    /// The match key: the lowercased name ([`ProfileName::key`]).
    #[must_use]
    pub fn key(&self) -> String {
        self.0.key()
    }
}

impl From<ProfileName> for ControlName {
    fn from(name: ProfileName) -> Self {
        Self(name)
    }
}

impl TryFrom<String> for ControlName {
    type Error = crate::profile::FieldError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        ProfileName::try_from(value.as_str()).map(Self)
    }
}

impl TryFrom<&str> for ControlName {
    type Error = crate::profile::FieldError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        ProfileName::try_from(value).map(Self)
    }
}

impl From<ControlName> for String {
    fn from(name: ControlName) -> Self {
        name.0.as_str().to_owned()
    }
}

impl fmt::Debug for ControlName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ControlName(<redacted>)")
    }
}

/// Checks a short display text: 1..=`max` chars, none of them a control character
/// (`char::is_control`).
fn plain_text(value: &str, max: usize) -> bool {
    !value.is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

/// Why a [`ReasonText`] or [`HostText`] was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a control text is 1 to its maximum of chars with no control character")]
pub struct TextError;

/// The reason of a failed connect: the menu's status line, 1–256 chars, no control character.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ReasonText(String);

impl ReasonText {
    /// `text` cut to [`MAX_REASON_CHARS`] chars with every control character replaced by a space;
    /// an empty text becomes `failed`.
    #[must_use]
    pub fn lossy(text: &str) -> Self {
        let cut: String = text
            .chars()
            .take(MAX_REASON_CHARS)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        if cut.is_empty() {
            Self("failed".to_owned())
        } else {
            Self(cut)
        }
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ReasonText {
    type Error = TextError;

    fn try_from(value: String) -> Result<Self, TextError> {
        if plain_text(&value, MAX_REASON_CHARS) {
            Ok(Self(value))
        } else {
            Err(TextError)
        }
    }
}

impl From<ReasonText> for String {
    fn from(text: ReasonText) -> Self {
        text.0
    }
}

/// A Profile's server host as `List` shows it: 1–255 chars, no control character.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct HostText(String);

impl HostText {
    /// The host.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for HostText {
    type Error = TextError;

    fn try_from(value: String) -> Result<Self, TextError> {
        if plain_text(&value, MAX_HOST_CHARS) {
            Ok(Self(value))
        } else {
            Err(TextError)
        }
    }
}

impl From<HostText> for String {
    fn from(text: HostText) -> Self {
        text.0
    }
}

/// Which Profile a `Connect` names (closed list).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    /// The Profile with this name, matched ignoring case.
    Name(ControlName),
    /// The Default Profile (task 022).
    Default,
}

/// What an `Activate` brings forward in the running Agent (closed list; task 037).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivateTarget {
    /// The menu-bar popover opens.
    Menu,
    /// The Settings window opens or comes forward.
    Settings,
}

impl ActivateTarget {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Menu => "menu",
            Self::Settings => "settings",
        }
    }
}

/// A message from `ocui` (or a second Agent launch) to the Agent. Decoded only through
/// [`decode_request`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum ControlRequest {
    /// The first message of a connection.
    Hello {
        /// The control protocol version `ocui` speaks.
        version: u32,
    },
    /// The Agent's Profiles.
    List {},
    /// A user connect of `profile`, as the menu's click.
    Connect {
        /// The Profile.
        profile: Target,
    },
    /// The menu's Disconnect.
    Disconnect {},
    /// A second Agent launch hands over (task 037): bring `what` forward.
    Activate {
        /// What to bring forward.
        what: ActivateTarget,
    },
}

/// The command of a connection, after its `Hello` (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlCommand {
    /// `List {}`.
    List,
    /// `Connect { profile }`.
    Connect(Target),
    /// `Disconnect {}`.
    Disconnect,
    /// `Activate { what }` (task 037).
    Activate(ActivateTarget),
}

/// The Agent's link to the Helper, as `List` reports it (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HelperLink {
    /// No answer from the Helper yet since the Agent started.
    Starting,
    /// The Helper could not be reached.
    Down,
    /// Subscribed to the Helper.
    Up,
}

/// One Profile in a `Profiles` reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListedProfile {
    /// The id.
    pub id: ProfileId,
    /// The name.
    pub name: ControlName,
    /// The server host.
    pub host: HostText,
    /// `true` for the Default Profile only.
    pub default: bool,
}

/// Why the Agent refused a `Connect` or `Disconnect` (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CliRefusal {
    /// `Connect` of the Default Profile with none set (or it names no listed Profile).
    NoDefaultProfile,
    /// No Profile has that name.
    NoSuchProfile,
    /// A connect is in flight or a Tunnel is connecting, or the Reconnect policy runs.
    AlreadyConnecting,
    /// Another Profile is connected (its name is the reply's `name`).
    ConnectedToOther,
    /// A prompt, the trust flow or a sign-in is open (`Connect`), or a command is in flight
    /// (`Disconnect`).
    Busy,
    /// The Agent has not heard from the Helper yet.
    AgentStarting,
    /// The Agent is quitting.
    Quitting,
}

/// What a `Disconnect` stops (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StopKind {
    /// A Tunnel.
    Disconnect,
    /// The Reconnect policy (and its Tunnel, when one runs).
    ReconnectCancelled,
    /// A connect waiting at a prompt or a sign-in.
    ConnectCancelled,
}

/// A protocol refusal (closed list); every one closes the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ControlError {
    /// Not a well-formed request: bad JSON, an extra or missing field, a bad value, a zero
    /// length.
    #[error("malformed message")]
    Malformed,
    /// A frame longer than 64 KiB.
    #[error("frame too large")]
    FrameTooLarge,
    /// `Hello` named another version.
    #[error("unsupported version")]
    UnsupportedVersion,
    /// A well-formed object whose `type` is not a request.
    #[error("unknown message")]
    UnknownMessage,
    /// A request before `Hello`.
    #[error("hello required")]
    HelloRequired,
    /// A frame after the command (a second `Hello` or command included).
    #[error("unexpected message")]
    UnexpectedMessage,
    /// The peer is not allowed.
    #[error("peer rejected")]
    PeerRejected,
    /// Too many connections are open.
    #[error("too many clients")]
    TooManyClients,
    /// A frame did not arrive in time.
    #[error("read timeout")]
    ReadTimeout,
}

/// A message from the Agent to `ocui`. Decoded only through [`decode_reply`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum ControlReply {
    /// The answer to `Hello`.
    Hello {
        /// The Agent's control protocol version.
        version: u32,
    },
    /// The answer to `List`.
    Profiles {
        /// Every Profile, in the menu's order.
        profiles: Vec<ListedProfile>,
        /// The Agent's link to the Helper.
        helper: HelperLink,
    },
    /// The connect started (the menu's click); a final reply follows.
    Started {
        /// The Profile.
        profile_id: ProfileId,
        /// Its name.
        name: ControlName,
    },
    /// The Profile is connected (final).
    Connected {
        /// The Profile.
        profile_id: ProfileId,
        /// Its name.
        name: ControlName,
        /// The assigned address.
        ip: IpAddr,
        /// `true` when it was already connected before this `Connect`.
        already: bool,
    },
    /// The connect ended without a Tunnel (final).
    Failed {
        /// The menu's status line.
        reason: ReasonText,
    },
    /// Refused before anything started (final).
    Refused {
        /// Why.
        refusal: CliRefusal,
        /// The connected Profile's name, for `ConnectedToOther` only.
        name: Option<ControlName>,
    },
    /// The Agent's link to the Helper is down (final).
    HelperDown {},
    /// Nothing to disconnect (final).
    NotConnected {},
    /// The disconnect started; a final reply follows.
    Stopping {
        /// What it stops.
        what: StopKind,
    },
    /// The disconnect ended (final).
    Disconnected {
        /// What it stopped.
        what: StopKind,
    },
    /// The answer to `Activate` (final; task 037).
    Activated {},
    /// A protocol refusal (final); the connection closes.
    Error {
        /// Why.
        error: ControlError,
    },
}

impl ControlReply {
    /// `true` for every reply but `Hello`, `Started` and `Stopping`: the last of its command.
    #[must_use]
    pub const fn is_final(&self) -> bool {
        !matches!(
            self,
            Self::Hello { .. } | Self::Started { .. } | Self::Stopping { .. }
        )
    }

    /// The kind, for logs.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Hello { .. } => "hello",
            Self::Profiles { .. } => "profiles",
            Self::Started { .. } => "started",
            Self::Connected { .. } => "connected",
            Self::Failed { .. } => "failed",
            Self::Refused { .. } => "refused",
            Self::HelperDown {} => "helper_down",
            Self::NotConnected {} => "not_connected",
            Self::Stopping { .. } => "stopping",
            Self::Disconnected { .. } => "disconnected",
            Self::Activated {} => "activated",
            Self::Error { .. } => "error",
        }
    }
}

/// Decodes one request body: [`ControlError::UnknownMessage`] for a well-formed object whose
/// `type` is not in [`KNOWN_CONTROL_REQUESTS`]; [`ControlError::Malformed`] for everything else
/// that is not exactly one request in its canonical form (`canonical`: bad UTF-8 or JSON, no
/// `type`, a missing, extra or bad field, a duplicate key, or any other JSON that decodes but is
/// not what the decoded request encodes to, such as `"what":{"Menu":null}` for `"what":"Menu"`).
///
/// # Errors
/// The two refusals above.
pub fn decode_request(body: &[u8]) -> Result<ControlRequest, ControlError> {
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| ControlError::Malformed)?;
    let serde_json::Value::Object(map) = &value else {
        return Err(ControlError::Malformed);
    };
    let Some(serde_json::Value::String(kind)) = map.get("type") else {
        return Err(ControlError::Malformed);
    };
    if !KNOWN_CONTROL_REQUESTS.contains(&kind.as_str()) {
        return Err(ControlError::UnknownMessage);
    }
    canonical(body, &value)
}

/// Decodes one reply body; anything that is not exactly one [`ControlReply`] in its canonical
/// form (`canonical`) is refused.
///
/// # Errors
/// [`ControlError::Malformed`].
pub fn decode_reply(body: &[u8]) -> Result<ControlReply, ControlError> {
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| ControlError::Malformed)?;
    canonical(body, &value)
}

/// The control boundary's one decode step (task 037, review r1 F2): `body` decoded as `T`, kept
/// only when `T`'s own `Serialize` writes it back as exactly `value` (the same body parsed as
/// JSON; objects compared as maps, so key order is free). The frames accepted are therefore
/// exactly the encodings of `T`'s values: serde's other accepted forms (a unit variant written
/// as a one-key map `{"Menu":null}` or `{"Menu":{}}`, an `Option` field left out) are refused
/// for every type a control message reaches, with no per-type list. The typed decode reads the
/// bytes again, so a duplicate key (which `Value` would merge) is refused by serde's own field
/// check.
///
/// # Errors
/// [`ControlError::Malformed`]: the typed decode fails, or its encoding differs from `value`
/// (the default branch: anything but equality refuses).
pub(crate) fn canonical<T: Serialize + serde::de::DeserializeOwned>(
    body: &[u8],
    value: &serde_json::Value,
) -> Result<T, ControlError> {
    let decoded = serde_json::from_slice::<T>(body).map_err(|_| ControlError::Malformed)?;
    match serde_json::to_value(&decoded) {
        Ok(encoded) if encoded == *value => Ok(decoded),
        _ => Err(ControlError::Malformed),
    }
}
