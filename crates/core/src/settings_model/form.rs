//! The editor's form: its buffers, per-field validation through 001's and 004's types, and the
//! Keychain plan of a Save.

use std::fmt;

use secrecy::SecretString;

use crate::credentials::{CredentialError, Password};
use crate::profile::{
    AuthGroup, Field, FieldError, Profile, ProfileInput, ProfileName, Protocol, Reason,
    ReconnectTimeout, ServerUrl, Username,
};

use super::PasswordStatus;
use super::password_buffer::PasswordBuffer;
use super::text::{field_text, password_text};

/// A field of the editor that can show an inline error (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormField {
    /// Name.
    Name,
    /// Server.
    Server,
    /// Protocol.
    Protocol,
    /// Username.
    Username,
    /// Auth group.
    AuthGroup,
    /// Reconnect timeout (seconds).
    ReconnectTimeout,
    /// Password.
    Password,
}

impl FormField {
    /// The editor field of a `profiles.toml` key; `None` for keys the editor has no field for
    /// (`schema_version`, `profile`, `id`, `server_fingerprint`).
    #[must_use]
    pub const fn of(field: Field) -> Option<Self> {
        match field {
            Field::Name => Some(Self::Name),
            Field::ServerUrl => Some(Self::Server),
            Field::Protocol => Some(Self::Protocol),
            Field::Username => Some(Self::Username),
            Field::AuthGroup => Some(Self::AuthGroup),
            Field::ReconnectTimeoutSecs => Some(Self::ReconnectTimeout),
            Field::SchemaVersion | Field::Profile | Field::Id | Field::ServerFingerprint => None,
        }
    }
}

/// The editor's text fields and choices, without the password: what Save compares against.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Fields {
    /// Name.
    pub name: String,
    /// Server.
    pub server: String,
    /// Protocol (from the drop-down of [`Protocol::ALL`]).
    pub protocol: Protocol,
    /// Username.
    pub username: String,
    /// Auth group (empty is none).
    pub auth_group: String,
    /// Reconnect timeout in seconds, as typed (empty is none).
    pub reconnect_timeout: String,
    /// The Server fingerprint (read-only; `Clear` sets `None`).
    pub fingerprint: Option<String>,
}

impl Fields {
    /// The fields of a saved Profile.
    #[must_use]
    pub fn of(profile: &Profile) -> Self {
        let f = profile.fields();
        Self {
            name: f.name().as_str().to_owned(),
            server: f.server_url().as_str().to_owned(),
            protocol: f.protocol(),
            username: f.username().as_str().to_owned(),
            auth_group: f
                .auth_group()
                .map_or_else(String::new, |g| g.as_str().to_owned()),
            reconnect_timeout: f
                .options()
                .reconnect_timeout_secs
                .map_or_else(String::new, |t| t.secs().to_string()),
            fingerprint: f.server_fingerprint().map(|p| p.as_str().to_owned()),
        }
    }

    /// A new Profile's fields: `name`, protocol `AnyConnect`, the rest empty.
    #[must_use]
    pub fn new_profile(name: String) -> Self {
        Self {
            name,
            ..Self::default()
        }
    }
}

impl fmt::Debug for Fields {
    /// Prints the protocol and whether a fingerprint is set; every text is redacted.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fields")
            .field("text", &"<redacted>")
            .field("protocol", &self.protocol)
            .field("fingerprint", &self.fingerprint.is_some())
            .finish_non_exhaustive()
    }
}

/// The editor's buffers: the fields, the `Remember password` checkbox and the password typed.
#[derive(Debug, Default)]
pub struct FormBuffers {
    /// The fields.
    pub fields: Fields,
    /// `Remember password`.
    pub remember: bool,
    /// The password typed (empty when none).
    pub password: PasswordBuffer,
}

/// What [`validate`] accepts: the Profile input and the password typed (only with Remember on).
pub struct ValidForm {
    /// The input for 001's store.
    pub input: ProfileInput,
    /// The password typed, when Remember is on and something was typed.
    pub password: Option<Password>,
}

/// Checks every field through its own 001 constructor (and the password through 004's rule
/// when Remember is on and something was typed), collecting every refusal in field order.
///
/// # Errors
///
/// Each refused field with its fixed text.
pub fn validate(form: &FormBuffers) -> Result<ValidForm, Vec<(FormField, &'static str)>> {
    let f = &form.fields;
    let mut errors = Vec::new();
    let mut check = |r: Result<(), FieldError>, field: FormField| {
        if let Err(e) = r {
            errors.push((field, field_text(field, e.reason)));
        }
    };
    check(
        ProfileName::try_from(f.name.as_str()).map(drop),
        FormField::Name,
    );
    check(
        ServerUrl::try_from(f.server.as_str()).map(drop),
        FormField::Server,
    );
    check(
        Username::try_from(f.username.as_str()).map(drop),
        FormField::Username,
    );
    let auth_group = (!f.auth_group.is_empty()).then(|| f.auth_group.clone());
    if let Some(g) = &auth_group {
        check(
            AuthGroup::try_from(g.as_str()).map(drop),
            FormField::AuthGroup,
        );
    }
    let timeout = if f.reconnect_timeout.is_empty() {
        None
    } else if let Ok(n) = f.reconnect_timeout.parse::<i64>() {
        check(
            ReconnectTimeout::try_from(n).map(drop),
            FormField::ReconnectTimeout,
        );
        Some(n)
    } else {
        check(
            Err(FieldError::new(
                Field::ReconnectTimeoutSecs,
                Reason::BadFormat,
            )),
            FormField::ReconnectTimeout,
        );
        None
    };
    let password = if form.remember && !form.password.is_empty() {
        match Password::parse(SecretString::from(form.password.as_str().to_owned())) {
            Ok(p) => Some(p),
            Err(e) => {
                let text = match e {
                    CredentialError::InvalidInput(rule) => password_text(rule),
                    _ => "Bad format",
                };
                errors.push((FormField::Password, text));
                None
            }
        }
    } else {
        None
    };
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(ValidForm {
        input: ProfileInput {
            name: f.name.clone(),
            server_url: f.server.clone(),
            protocol: Some(f.protocol.as_str().to_owned()),
            username: f.username.clone(),
            auth_group,
            reconnect_timeout_secs: timeout,
            server_fingerprint: f.fingerprint.clone(),
        },
        password,
    })
}

/// The Keychain steps of a Save (closed list); the reducer builds it only through
/// [`keychain_plan`].
#[derive(Debug)]
pub enum KeychainPlan {
    /// No Keychain call.
    Keep,
    /// Store the typed password under the saved username.
    Set(Password),
    /// Delete the password of the saved username (the Session cookie stays).
    Remove,
    /// Move the password from `old` to the saved username (the typed one, or the stored one
    /// when `None`), then delete `old` and the Session cookie.
    Move {
        /// The username before the Save.
        old: Username,
        /// The typed password, if any.
        password: Option<Password>,
    },
    /// Delete the password of `old` and the Session cookie.
    DropOld {
        /// The username before the Save.
        old: Username,
    },
}

/// A [`KeychainPlan`] without its password, for comparisons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanKind {
    /// `Keep`.
    Keep,
    /// `Set`.
    Set,
    /// `Remove`.
    Remove,
    /// `Move`, with whether a password was typed.
    Move {
        /// The old username.
        old: Username,
        /// Whether the plan holds a typed password.
        typed: bool,
    },
    /// `DropOld`.
    DropOld {
        /// The old username.
        old: Username,
    },
}

impl KeychainPlan {
    /// The plan without its password.
    #[must_use]
    pub fn kind(&self) -> PlanKind {
        match self {
            Self::Keep => PlanKind::Keep,
            Self::Set(_) => PlanKind::Set,
            Self::Remove => PlanKind::Remove,
            Self::Move { old, password } => PlanKind::Move {
                old: old.clone(),
                typed: password.is_some(),
            },
            Self::DropOld { old } => PlanKind::DropOld { old: old.clone() },
        }
    }
}

/// What a Save of the editor does in the Keychain (the plan's closed table, task 011 plan F1).
#[derive(Debug, Clone, Copy)]
pub struct PlanInput<'a> {
    /// The saved username before the Save (`None` for a new Profile).
    pub old: Option<&'a Username>,
    /// The username being saved.
    pub new: &'a str,
    /// `Remember password` now.
    pub remember: bool,
    /// `Remember password` at the baseline (on only for `Stored`).
    pub baseline_remember: bool,
    /// The password status at the baseline.
    pub status: PasswordStatus,
}

/// The plan of a Save, by the closed table: only `Remember on` rows hold a typed password; an
/// item is deleted without a move only when Remember was turned off from `Stored`, or the
/// status is `NotStored`; an `Unknown` status never yields `Remove` or `DropOld`.
#[must_use]
pub fn keychain_plan(i: PlanInput<'_>, typed: Option<Password>) -> KeychainPlan {
    let typed = if i.remember { typed } else { None };
    let turned_off = i.baseline_remember && !i.remember;
    let Some(old) = i.old else {
        return typed.map_or(KeychainPlan::Keep, KeychainPlan::Set);
    };
    if old.as_str() == i.new {
        return if i.remember {
            typed.map_or(KeychainPlan::Keep, KeychainPlan::Set)
        } else if turned_off {
            KeychainPlan::Remove
        } else {
            KeychainPlan::Keep
        };
    }
    let old = old.clone();
    let moved = |password| KeychainPlan::Move {
        old: old.clone(),
        password,
    };
    if i.remember {
        return match (typed, i.status) {
            (Some(p), _) => moved(Some(p)),
            (None, PasswordStatus::Stored | PasswordStatus::Unknown) => moved(None),
            (None, PasswordStatus::NotStored) => KeychainPlan::DropOld { old },
        };
    }
    match (turned_off, i.status) {
        (true, _) | (false, PasswordStatus::NotStored) => KeychainPlan::DropOld { old },
        // `Stored` without "turned off" can't happen (its baseline is on); move, never drop.
        (false, PasswordStatus::Unknown | PasswordStatus::Stored) => moved(None),
    }
}
