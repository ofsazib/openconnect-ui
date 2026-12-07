//! The fixed texts of the Settings window (closed tables keyed by typed values). No text here
//! holds a field value, a password or a path: Profile names enter only the prompt texts.

use crate::credentials::{CredentialError, PasswordRule};
use crate::import::{ImportError, Item, Why};
use crate::login_item::{LoginItemError, LoginItemJob, LoginItemStatus, UnknownStatus};
use crate::profile::{Reason, StoreError};
use crate::totp::TotpInputError;

use super::ReadOnlyCause;
use super::form::FormField;

/// The note shown while the selected Profile is the active one.
pub const ACTIVE_NOTE: &str = "Changes apply on next connect";
/// The tooltip of `+` and `Duplicate` at 100 Profiles.
pub const AT_CAP: &str = "At most 100 Profiles";
/// The tooltip of `Delete` for the active Profile.
pub const DISCONNECT_FIRST: &str = "Disconnect first";
/// A stored secret's row (task 042): no field and nothing of the secret is drawn.
pub const IN_KEYCHAIN: &str = "In Keychain";
/// The button that reveals a stored secret's empty field (task 042).
pub const CHANGE: &str = "Change";
/// The button under a revealed field that shows `In Keychain` again (task 042).
pub const CANCEL: &str = "Cancel";
/// The AccessKit label of the password's `Change` (task 042).
pub const CHANGE_PASSWORD: &str = "Change password";
/// The AccessKit label of the TOTP secret's `Change` (task 042).
pub const CHANGE_TOTP: &str = "Change TOTP secret";
/// The AccessKit label of the password's `Cancel` (task 042).
pub const CANCEL_PASSWORD: &str = "Cancel password change";
/// The AccessKit label of the TOTP secret's `Cancel` (task 042).
pub const CANCEL_TOTP: &str = "Cancel TOTP secret change";
/// The empty state's text: no Profile yet (task 042).
pub const EMPTY_STATE: &str = "Add a Profile to get started";
/// The sidebar's items in order (task 042; closed list, one per [`super::SettingsTab`]).
pub const SECTIONS: [(super::SettingsTab, &str); 4] = [
    (super::SettingsTab::Profiles, "Profiles"),
    (super::SettingsTab::Trusted, "Trusted"),
    (super::SettingsTab::History, "History"),
    (super::SettingsTab::General, GENERAL),
];
/// The note of the disabled `Single sign-on (browser)` choice, and the inline text of an `sso`
/// Profile with another protocol (task 020).
pub const SSO_ANYCONNECT_ONLY: &str = "Single sign-on is supported for AnyConnect only";
/// The help text of the DNS section (task 026), shown in `Use these DNS servers` mode.
pub const DNS_HELP: &str = "These servers answer every name while connected. An IPv6 server is \
unreachable on an IPv4-only Tunnel. In a split tunnel, a server outside the Tunnel's networks is \
reached outside the Tunnel unless a route covers it.";
/// The first new-Profile name.
pub const NEW_PROFILE: &str = "New Profile";

/// The inline text of a refused field (closed table; exhaustive over [`Reason`]).
#[must_use]
pub const fn field_text(field: FormField, reason: Reason) -> &'static str {
    match reason {
        Reason::NotUnique => "Another Profile has this name",
        Reason::Empty => match field {
            FormField::Server => "Enter a server",
            FormField::IncludeList => "Add at least one network",
            FormField::DnsServerList => "Add at least one DNS server",
            _ => "Required",
        },
        Reason::TooLong => match field {
            FormField::Name => "At most 64 characters",
            FormField::Username => "At most 256 characters",
            FormField::AuthGroup => "At most 128 characters",
            FormField::SearchDomain(_) => "Labels at most 63 characters, the name at most 253",
            _ => "Too long",
        },
        Reason::ControlChar => "Contains a control character",
        Reason::Whitespace => "Must not contain spaces",
        Reason::LeadingDash => "Must not start with \"-\"",
        Reason::NotInList => "Not an allowed value",
        Reason::OutOfRange => match field {
            FormField::ReconnectTimeout => "Must be 10–3600 seconds",
            FormField::Include(_) | FormField::Extra(_) => {
                "The prefix must be /8–/32 (IPv4) or /16–/128 (IPv6)"
            }
            _ => "Out of range",
        },
        Reason::BadFormat => match field {
            FormField::ReconnectTimeout => "Must be a whole number of seconds",
            FormField::Include(_) | FormField::Extra(_) => "Not a network (e.g. 10.0.0.0/8)",
            FormField::DnsServer(_) => "Not an IP address (e.g. 9.9.9.9)",
            FormField::SearchDomain(_) => "Not a domain name (e.g. corp.example, no trailing dot)",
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
        Reason::NotSupported => match field {
            FormField::IncludeList => "Only used with \"Only these networks\"",
            FormField::DnsServerList | FormField::SearchDomainList => {
                "Only used with \"Use these DNS servers\""
            }
            _ => SSO_ANYCONNECT_ONLY,
        },
        Reason::HostBits => "Host bits must be zero (e.g. 10.0.0.0/8, not 10.0.0.1/8)",
        Reason::Reserved => match field {
            FormField::DnsServer(_) => {
                "Not a unicast address (loopback, link-local, multicast, reserved or unspecified)"
            }
            _ => "A loopback, link-local, multicast or unspecified range",
        },
        Reason::NotCanonical => "Write it in short lowercase form (e.g. 2001:db8::/32)",
        Reason::Duplicate => match field {
            FormField::DnsServer(_) | FormField::SearchDomain(_) => "Already in the list",
            _ => "Already in a route list",
        },
        Reason::TooMany => match field {
            FormField::DnsServerList => "At most 4 DNS servers",
            FormField::SearchDomainList => "At most 8 search domains",
            _ => "At most 64 networks",
        },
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

/// The inline text of a refused TOTP secret (task 019; closed table, exhaustive over
/// [`TotpInputError`]). No text holds any part of the input.
#[must_use]
pub const fn totp_text(e: TotpInputError) -> &'static str {
    match e {
        TotpInputError::Empty => "Required",
        TotpInputError::TooLong => "At most 1024 bytes",
        TotpInputError::NotSupportedLink => "Only otpauth:// links are accepted",
        TotpInputError::Hotp => "HOTP links are not supported",
        TotpInputError::NotTotp => "Only otpauth://totp/ links are accepted",
        TotpInputError::BadLink | TotpInputError::BadQuery => "Not a valid otpauth link",
        TotpInputError::UnknownParameter => "The link has a parameter that is not supported",
        TotpInputError::Duplicate => "The link repeats a parameter",
        TotpInputError::MissingSecret => "The link has no secret",
        TotpInputError::BadBase32 => "Not a base32 key",
        TotpInputError::KeyTooShort => "The key is shorter than 16 characters",
        TotpInputError::KeyTooLong => "The key is longer than 128 characters",
        TotpInputError::BadAlgorithm => "Only SHA1, SHA256 and SHA512 are supported",
        TotpInputError::BadDigits => "Only 6 or 8 digits are supported",
        TotpInputError::BadPeriod => "Only a 30-second period is supported",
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
        | CredentialError::InvalidTotp
        | CredentialError::Other(_) => "Keychain error",
    }
}

/// The import sheet's status line while a read runs.
pub const READING: &str = "Reading…";
/// The import sheet's status line when a read found nothing to import or list.
pub const NOTHING_FOUND: &str = "Nothing to import was found";
/// The tooltip of `Import…` at 100 Profiles.
pub const IMPORT_AT_CAP: &str = AT_CAP;

/// The text of a whole-input import refusal (closed table; exhaustive over [`ImportError`]).
#[must_use]
pub const fn import_error_text(e: ImportError) -> &'static str {
    match e {
        ImportError::TooLarge => {
            "Too large: AnyConnect files up to 1 MiB, command lines up to 4 KiB"
        }
        ImportError::NotUtf8 => "This file is not UTF-8 text",
        ImportError::Dtd => "This file has a DTD; files with a DTD are not read",
        ImportError::Entity => {
            "This file uses an XML entity; only &amp; &lt; &gt; &apos; &quot; and character references are read"
        }
        ImportError::ExternalReference => {
            "This file has a processing instruction (an external reference); it is not read"
        }
        ImportError::TooDeep => "This file nests elements more than 32 deep",
        ImportError::TooManyEntries => "This file has more than 100 host entries",
        ImportError::NotAnyConnectProfile => "This is not an AnyConnect profile",
        ImportError::Malformed => "This file is not well-formed XML",
        ImportError::ControlChar => "The pasted text holds a control character",
        ImportError::MissingQuote => "The pasted text has a quote that is not closed",
        ImportError::Empty => "Paste an openconnect command line first",
        ImportError::NoServer => "The command line names no server",
        ImportError::MoreThanOneServer => "The command line names more than one server",
        ImportError::NotOpenconnectCommand => {
            "Paste a command that starts with openconnect (or sudo openconnect)"
        }
        ImportError::ShellSyntax => {
            "Pipes, redirections, parentheses and command separators (; & or a line break) can't be imported; paste the openconnect command alone"
        }
        ImportError::NotRegularFile => "Not a regular file",
        ImportError::Io(_) => "The file could not be read",
        ImportError::NoCiscoProfiles => "No AnyConnect profiles found",
    }
}

/// The reason text of a `Not imported` row (closed table; exhaustive over [`Why`]). A 001
/// refusal reads `<field key>: <reason>`.
#[must_use]
pub fn import_why_text(why: Why) -> String {
    match why {
        Why::UnsupportedElement => "unsupported element".to_owned(),
        Why::UnsupportedOption => "unsupported option".to_owned(),
        Why::SecretOption => "secrets and scripts are never imported".to_owned(),
        Why::NotPinSha256 => "only pin-sha256 values are imported".to_owned(),
        Why::MissingValue => "no value".to_owned(),
        Why::Overridden => "given again later; the last one is imported".to_owned(),
        Why::ServerHasPath => "the server already has a URL path".to_owned(),
        Why::RepeatedElement => "repeated in its host entry; the entry is not imported".to_owned(),
        Why::NestedElement => "holds another element; the entry is not imported".to_owned(),
        Why::Invalid(e) => format!("{}: {}", e.field.key(), e.reason),
        Why::Duplicate => "same as an earlier entry".to_owned(),
        Why::OverCap => "more than 100 Profiles".to_owned(),
        Why::FileRefused(e) => import_error_text(e).to_owned(),
    }
}

/// The item text of a `Not imported` row (closed table; exhaustive over [`Item`]).
#[must_use]
pub fn import_item_text(item: &Item) -> String {
    match item {
        Item::Element(n) | Item::Entry(n) | Item::File(n) => n.as_str().to_owned(),
        Item::EntryElement { entry, element } => {
            format!("{}: {}", entry.as_str(), element.as_str())
        }
        Item::Flag(f) => f.text().to_owned(),
        Item::CommandLine => "command line".to_owned(),
        Item::More(n) => format!("… and {n} more"),
    }
}

/// The cap note: only `room` more Profiles fit.
#[must_use]
pub fn cap_note(room: usize) -> String {
    let s = if room == 1 { "" } else { "s" };
    format!("Only {room} more Profile{s} fit (at most 100)")
}

/// The shared-username prompt for `n` checked candidates without a username.
#[must_use]
pub fn username_needed(n: usize) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("Enter a username for {n} Profile{s}")
}

/// The banner after an import saved `n` Profiles.
#[must_use]
pub fn imported_banner(n: usize) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("Imported {n} Profile{s}")
}

/// The sheet's error after a refused `Import`.
#[must_use]
pub fn import_refused_text(e: &StoreError) -> String {
    match e {
        StoreError::Invalid(fe) => format!("Not imported: {fe}"),
        other => store_banner(other).map_or_else(
            || "Not imported".to_owned(),
            |t| t.replacen("Not saved", "Not imported", 1),
        ),
    }
}

/// The General section's name (task 021; the sidebar item since task 042).
pub const GENERAL: &str = "General";
/// The login-item toggle's label.
pub const OPEN_AT_LOGIN: &str = "Open at login";
/// The General section's command-line row label (task 036).
pub const CLI_TOOL: &str = "Command-line tool";
/// The `Command-line tool` row's button (task 036).
pub const CLI_COPY: &str = "Copy";
/// The `Command-line tool` row outside an app bundle (task 036).
pub const CLI_TOOL_NOTE: &str = "Available when run from the app bundle";
/// The note under the toggle while approval is pending (`requiresApproval`). The task writes
/// `System Settings → Login Items`; egui's bundled font has no U+2192, so the text uses `>`.
pub const NEEDS_APPROVAL: &str = "Needs approval in System Settings > Login Items";
/// The note when the app is not run from an `.app` bundle (`AppLocation::NotBundled`).
pub const INSTALLED_ONLY: &str = "Available in the installed app only";
/// The note when the app's bundle is outside /Applications and ~/Applications
/// (`AppLocation::Elsewhere`).
pub const MOVE_TO_APPLICATIONS: &str = "Move OpenConnect UI to Applications to open it at login";
/// The button that opens System Settings > Login Items.
pub const OPEN_LOGIN_ITEMS: &str = "Open Login Items…";

/// The inline text of a failed register / unregister call (closed table; exhaustive over
/// [`LoginItemError`]).
#[must_use]
pub fn login_item_error_text(e: LoginItemError) -> String {
    match e {
        LoginItemError::LaunchDeniedByUser => {
            "Open at login was not changed: denied in System Settings > Login Items".to_owned()
        }
        LoginItemError::InvalidSignature => {
            "Open at login was not changed: the app's code signature is not valid".to_owned()
        }
        LoginItemError::AlreadyRegistered
        | LoginItemError::JobNotFound
        | LoginItemError::Other(_) => {
            format!("Open at login was not changed (error {})", e.code())
        }
    }
}

/// The inline text when a register / unregister call returned `Ok` but the status read back is
/// unchanged (closed table over job × status).
#[must_use]
pub fn login_item_not_applied_text(job: LoginItemJob, status: LoginItemStatus) -> String {
    let label = match status {
        LoginItemStatus::Enabled => "enabled",
        LoginItemStatus::NotRegistered => "not registered",
        LoginItemStatus::RequiresApproval => "needs approval",
        LoginItemStatus::NotFound => "not found",
    };
    match job {
        LoginItemJob::Register => {
            format!("macOS did not register OpenConnect UI (status: {label})")
        }
        LoginItemJob::Unregister => {
            format!("macOS did not remove OpenConnect UI from Login Items (status: {label})")
        }
        LoginItemJob::Read | LoginItemJob::OpenLoginItems => {
            format!("Open at login status did not change (status: {label})")
        }
    }
}

/// The inline text of a status value outside the four known ones.
#[must_use]
pub fn unknown_status_text(u: UnknownStatus) -> String {
    format!("Open at login status not recognised (code {})", u.0)
}

/// The Connect on launch toggle's label (task 022).
pub const CONNECT_ON_LAUNCH: &str = "Connect on launch";
/// The Show in Dock toggle's label (task 046).
pub const SHOW_IN_DOCK: &str = "Show in Dock while a window is open";
/// The note under the Show in Dock toggle (task 046).
pub const DOCK_NOTE: &str = "Closing this window keeps OpenConnect UI running in the menu bar.";
/// The editor's button that makes the selected Profile the Default Profile.
pub const MAKE_DEFAULT: &str = "Make Default";
/// The Default Profile's mark on its list row.
pub const DEFAULT_MARK: &str = "★";
/// The mark's accessible label.
pub const DEFAULT_LABEL: &str = "default";

/// The note under the Connect on launch toggle: `Connects <name> when the app starts`.
#[must_use]
pub fn connects_on_launch(name: &str) -> String {
    format!("Connects {name} when the app starts")
}

/// The General section's error while `settings.toml` can't be read.
#[must_use]
pub fn settings_unreadable(e: &crate::settings::SettingsLoadError) -> String {
    format!("Settings not changed: {e}")
}

/// The General section's error after a refused or failed settings write.
#[must_use]
pub fn settings_not_saved(e: super::launch::AppJobError) -> String {
    format!("Settings not saved: {e}")
}

/// The heading of the Trusted networks section (task 023).
pub const TRUSTED_NETWORKS: &str = "Trusted networks";
/// The name field's label.
pub const NETWORK_NAME: &str = "Network name";
/// `Add`'s accessible label (Trusted).
pub const ADD_TRUSTED: &str = "Add trusted network";
/// The button that adds the current Wi-Fi network.
pub const ADD_CURRENT: &str = "Add current network";
/// The button that removes the selected network.
pub const REMOVE: &str = "Remove";
/// `Remove`'s accessible label.
pub const REMOVE_TRUSTED: &str = "Remove trusted network";
/// The toggle's label.
pub const DISCONNECT_ON_TRUSTED: &str = "Disconnect when I join a trusted network";
/// The note while Location is denied, restricted or unknown.
pub const LOCATION_NOTE: &str = "Needs Location access to see Wi-Fi names";
/// The note's button.
pub const OPEN_PRIVACY: &str = "Open Privacy Settings…";
/// `Add current network` with no Wi-Fi name (or a failed read).
pub const NOT_ON_WIFI: &str = "Not connected to a Wi-Fi network";
/// `Add current network` before Location is authorized.
pub const ALLOW_LOCATION: &str = "Allow Location access to add the current network";

/// The Trusted group's text while the list has no network (task 045.03).
pub const NO_TRUSTED: &str =
    "No trusted networks yet. Add one by name or with Add current network.";
/// The button that adds the typed network name (task 045.03; it was `+`).
pub const ADD: &str = "Add";
/// The History table's empty row (task 045.03).
pub const NO_CONNECTIONS: &str = "No connections yet.";
/// The Profile form's label of the reconnect timeout field (task 045.03).
pub const RECONNECT_TIMEOUT: &str = "Reconnect timeout (s)";

/// A row's accessible label: `Trusted network <n>` (1-based).
#[must_use]
pub fn trusted_row_label(n: usize) -> String {
    format!("Trusted network {n}")
}

// Task 045: the restyled window's fixed texts.

/// The detail pane's button that moves focus to the editor's `Name` field.
pub const EDIT: &str = "Edit";
/// The detail pane's button while the selected Profile is not connected.
pub const CONNECT: &str = "Connect";
/// The detail pane's button while the selected Profile is connected or connecting.
pub const DISCONNECT: &str = "Disconnect";
/// The detail pane's state line while the selected Profile is not connected.
pub const NOT_CONNECTED: &str = "Not connected";
/// The Uptime card's label.
pub const UPTIME: &str = "Uptime";
/// The Uptime card's value while the selected Profile is not connected.
pub const NO_UPTIME: &str = "—";
/// The Reconnect policy card's label.
pub const RECONNECT_POLICY: &str = "Reconnect policy";
/// The Reconnect policy card's value: the Agent always retries with backoff (spec §F5).
pub const AUTOMATIC: &str = "Automatic";
/// The Profile list's search field (placeholder and AccessKit label).
pub const SEARCH_PROFILES: &str = "Search profiles";
/// The Profile list while the search matches no row.
pub const NO_MATCH: &str = "No Profiles match";
/// The General section's first group's caption.
pub const STARTUP: &str = "STARTUP";
/// The General section's second group's caption.
pub const SHORTCUT_AND_TOOLS: &str = "SHORTCUT AND TOOLS";
/// The hint under `Open at login`.
pub const LOGIN_HINT: &str = "Start OpenConnect UI in the menu bar when you log in";
/// The hint under `Show in Dock while a window is open`.
pub const DOCK_HINT: &str = "The Dock icon goes away when you close the window";
/// The hint under `Connect on launch` (task 022's rule).
pub const LAUNCH_HINT: &str = "Connects the Default Profile when the app starts";
/// The hint under the `Toggle VPN shortcut` recorder (a Carbon global hotkey, task 024).
pub const SHORTCUT_HINT: &str = "Also works when another app is in front";
/// The editor's routing group caption.
pub const ROUTING_CAPTION: &str = "ROUTING";
/// The editor's DNS group caption.
pub const DNS_CAPTION: &str = "DNS";
/// The editor's kill-switch group caption.
pub const KILL_SWITCH_CAPTION: &str = "KILL SWITCH";

/// The Profile list's count line: `1 profile`, `<n> profiles`.
#[must_use]
pub fn profiles_count(n: usize) -> String {
    if n == 1 {
        "1 profile".to_owned()
    } else {
        format!("{n} profiles")
    }
}

/// The Reconnect policy card's second line: the Profile's openconnect timeout.
#[must_use]
pub fn timeout_line(secs: Option<u16>) -> String {
    match secs {
        Some(s) => format!("openconnect timeout {s} s"),
        None => "openconnect default timeout".to_owned(),
    }
}
