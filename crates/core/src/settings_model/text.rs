//! The fixed texts of the Settings window (closed tables keyed by typed values). No text here
//! holds a field value, a password or a path: Profile names enter only the prompt texts.

use crate::credentials::{CredentialError, PasswordRule};
use crate::profile::{Reason, StoreError};

use super::ReadOnlyCause;
use super::form::FormField;

/// The note shown while the selected Profile is the active one.
pub const ACTIVE_NOTE: &str = "Changes apply on next connect";
/// The tooltip of `+` and `Duplicate` at 100 Profiles.
pub const AT_CAP: &str = "At most 100 Profiles";
/// The tooltip of `Delete` for the active Profile.
pub const DISCONNECT_FIRST: &str = "Disconnect first";
/// The password field's placeholder while a password is stored.
pub const STORED_HINT: &str = "••••••••";
/// The first new-Profile name.
pub const NEW_PROFILE: &str = "New Profile";

/// The inline text of a refused field (closed table; exhaustive over [`Reason`]).
#[must_use]
pub const fn field_text(field: FormField, reason: Reason) -> &'static str {
    match reason {
        Reason::NotUnique => "Another Profile has this name",
        Reason::Empty => match field {
            FormField::Server => "Enter a server",
            _ => "Required",
        },
        Reason::TooLong => match field {
            FormField::Name => "At most 64 characters",
            FormField::Username => "At most 256 characters",
            FormField::AuthGroup => "At most 128 characters",
            _ => "Too long",
        },
        Reason::ControlChar => "Contains a control character",
        Reason::Whitespace => "Must not contain spaces",
        Reason::LeadingDash => "Must not start with \"-\"",
        Reason::NotInList => "Not an allowed value",
        Reason::OutOfRange => match field {
            FormField::ReconnectTimeout => "Must be 10–3600 seconds",
            _ => "Out of range",
        },
        Reason::BadFormat => match field {
            FormField::ReconnectTimeout => "Must be a whole number of seconds",
            _ => "Bad format",
        },
        Reason::Scheme => "Only https:// is allowed",
        Reason::UserInfo => "Must not contain \"user@\"",
        Reason::Query => "Must not contain \"?\"",
        Reason::Fragment => "Must not contain \"#\"",
        Reason::EmptyHost => "Enter a server",
        Reason::BadHost => "Not a valid host name or IP address",
        Reason::UnclosedBracket => "Missing \"]\"",
        Reason::BadPort => "Port must be 1–65535",
        Reason::BadPath => "The path holds a character that is not allowed",
    }
}

/// The inline text of a refused password (closed table; exhaustive over [`PasswordRule`]).
#[must_use]
pub const fn password_text(rule: PasswordRule) -> &'static str {
    match rule {
        PasswordRule::Empty => "Required",
        PasswordRule::TooLong => "At most 1024 bytes",
        PasswordRule::LineBreak => "Must not contain a line break",
        PasswordRule::Nul => "Must not contain NUL",
        PasswordRule::InvalidUtf8 => "Not valid UTF-8",
    }
}

/// The banner of a read-only store: 001's `LoadError` text (line and field, never a value).
#[must_use]
pub fn read_only_banner(cause: &ReadOnlyCause) -> String {
    match cause {
        ReadOnlyCause::Load(e) => format!("Profiles are read-only: {e}"),
        ReadOnlyCause::Unavailable => {
            "Profiles are read-only: the Profile folder could not be opened".to_owned()
        }
    }
}

/// The banner of a refused store write, or `None` for a field refusal (shown under its field).
#[must_use]
pub fn store_banner(e: &StoreError) -> Option<String> {
    Some(match e {
        StoreError::Invalid(_) => return None,
        StoreError::ReadOnly => {
            "Not saved: profiles.toml could not be read, so Profiles are read-only".to_owned()
        }
        StoreError::TooManyProfiles => "Not saved: at most 100 Profiles".to_owned(),
        StoreError::NotFound(_) => "Not saved: the Profile no longer exists".to_owned(),
        StoreError::Io(kind) => format!("Not saved: profiles.toml could not be written ({kind})"),
        StoreError::Encode => "Not saved: profiles.toml could not be written".to_owned(),
    })
}

/// The text of a Keychain error: `Locked`, `AccessDenied`, every other error.
#[must_use]
pub const fn keychain_error_text(e: CredentialError) -> &'static str {
    match e {
        CredentialError::Locked => "the Keychain is locked",
        CredentialError::AccessDenied => "Keychain access denied",
        CredentialError::NotFound
        | CredentialError::InvalidInput(_)
        | CredentialError::InvalidCookie(_)
        | CredentialError::Other(_) => "Keychain error",
    }
}
