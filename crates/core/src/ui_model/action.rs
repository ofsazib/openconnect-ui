//! The ids of the menu items, as the popover sends them back (`UiMsg::Menu`).

use std::fmt;

use crate::profile::ProfileId;

const PROFILE_PREFIX: &str = "profile:";
const EDIT_PREFIX: &str = "edit_profile:";

/// A menu item id (closed list). [`MenuId::parse`] reads exactly the strings [`fmt::Display`]
/// writes: `status`, `helper_action`, `helper_note`, `traffic`, `note`, `hotkey_note`, `cancel_sign_in`, `kill_switch_off`, `no_profiles`,
/// `profile:<uuid>`, `edit_profile:<uuid>` (task 045.02), `disconnect`, `settings`, `view_logs`, `quit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuId {
    /// The status line (disabled).
    Status,
    /// `Install Helper…` / `Update Helper…`, or the running op's text (disabled; task 029).
    HelperAction,
    /// The failed Helper op's note (disabled; task 029).
    HelperNote,
    /// The traffic counter line under the status line (disabled; task 027).
    Traffic,
    /// The note under the status line (disabled; task 012).
    Note,
    /// The `No default Profile` note a hotkey press shows for 5 s (disabled; task 024).
    HotkeyNote,
    /// `Cancel sign-in`, shown while an SSO sign-in runs (task 020).
    CancelSignIn,
    /// `Turn Off Kill Switch`, shown while the kill switch is on and the Tunnel is not
    /// connected (task 032).
    KillSwitchOff,
    /// The placeholder shown with zero Profiles (disabled).
    NoProfiles,
    /// One Profile.
    Profile(ProfileId),
    /// `Edit Profile…`, the Failed card's action after an authentication rejection: opens
    /// Settings on that Profile (task 045.02).
    EditProfile(ProfileId),
    /// `Disconnect`, shown while the active Profile id matches no Profile.
    Disconnect,
    /// `Settings…`: opens the Settings window (task 011).
    Settings,
    /// `View logs`.
    ViewLogs,
    /// `Quit`.
    Quit,
}

impl MenuId {
    /// The id of `s`: one of the closed list above, or `None` for every other string.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "status" => Some(Self::Status),
            "helper_action" => Some(Self::HelperAction),
            "helper_note" => Some(Self::HelperNote),
            "traffic" => Some(Self::Traffic),
            "note" => Some(Self::Note),
            "hotkey_note" => Some(Self::HotkeyNote),
            "cancel_sign_in" => Some(Self::CancelSignIn),
            "kill_switch_off" => Some(Self::KillSwitchOff),
            "no_profiles" => Some(Self::NoProfiles),
            "disconnect" => Some(Self::Disconnect),
            "settings" => Some(Self::Settings),
            "view_logs" => Some(Self::ViewLogs),
            "quit" => Some(Self::Quit),
            _ => {
                let (rest, make): (&str, fn(ProfileId) -> Self) =
                    if let Some(rest) = s.strip_prefix(EDIT_PREFIX) {
                        (rest, Self::EditProfile)
                    } else {
                        (s.strip_prefix(PROFILE_PREFIX)?, Self::Profile)
                    };
                let id = make(ProfileId::parse(rest).ok()?);
                // Only the canonical form the menu itself writes.
                (id.to_string() == s).then_some(id)
            }
        }
    }
}

impl fmt::Display for MenuId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status => f.write_str("status"),
            Self::HelperAction => f.write_str("helper_action"),
            Self::HelperNote => f.write_str("helper_note"),
            Self::Traffic => f.write_str("traffic"),
            Self::Note => f.write_str("note"),
            Self::HotkeyNote => f.write_str("hotkey_note"),
            Self::CancelSignIn => f.write_str("cancel_sign_in"),
            Self::KillSwitchOff => f.write_str("kill_switch_off"),
            Self::NoProfiles => f.write_str("no_profiles"),
            Self::Profile(id) => write!(f, "{PROFILE_PREFIX}{id}"),
            Self::EditProfile(id) => write!(f, "{EDIT_PREFIX}{id}"),
            Self::Disconnect => f.write_str("disconnect"),
            Self::Settings => f.write_str("settings"),
            Self::ViewLogs => f.write_str("view_logs"),
            Self::Quit => f.write_str("quit"),
        }
    }
}
