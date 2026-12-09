//! What the tray renders: the icon kind and frame, the menu items in order, and the popover's
//! status card (task 043).

use super::MenuId;
use crate::hotkey::Shortcut;
use crate::profile::ProfileId;
use crate::settings_model::text::{CANCEL, CONNECT, DISCONNECT};
use crate::traffic::Totals;

/// The menu-bar icon (closed list, FR-MENU-001).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconKind {
    /// The C1 glyph: open ring with a hollow centre.
    Disconnected,
    /// Dashed ring and a centre dot; the dashes step every 500 ms.
    Connecting,
    /// Solid ring, tether and dots.
    Connected,
    /// The connected glyph with a dashed ring: the Reconnect policy is waiting or attempting
    /// (task 010).
    Reconnecting,
    /// The disconnected glyph with a slash.
    Error,
}

/// The frame of an animated icon: `A` for still icons and the first half of each 500 ms step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnimFrame {
    /// First frame.
    A,
    /// Second frame.
    B,
}

/// One menu entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemSpec {
    /// A separator line.
    Separator,
    /// An item with a text label.
    Item {
        /// The id sent back when it is chosen.
        id: MenuId,
        /// The visible label.
        label: String,
        /// Whether it can be chosen.
        enabled: bool,
        /// Whether it shows a checkmark.
        checked: bool,
    },
}

impl ItemSpec {
    /// An item.
    #[must_use]
    pub fn item(id: MenuId, label: impl Into<String>, enabled: bool, checked: bool) -> Self {
        Self::Item {
            id,
            label: label.into(),
            enabled,
            checked,
        }
    }
}

/// The tray's whole rendering. `status` holds the Profile name and the assigned IP: a `View` is
/// rendered, never logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    /// The icon kind.
    pub icon: IconKind,
    /// The icon frame.
    pub frame: AnimFrame,
    /// The status line (also the first item's label).
    pub status: String,
    /// The menu items, in order.
    pub items: Vec<ItemSpec>,
    /// The item that shows the toggle shortcut as its key-equivalent hint, and the shortcut
    /// (task 024; display only).
    pub hint: Option<(MenuId, Shortcut)>,
    /// The popover's status card (task 043).
    pub card: Card,
    /// Why the Profile list is empty: `Some` exactly when the `NoProfiles` item is in `items`
    /// (task 043).
    pub empty: Option<EmptyKind>,
    /// What each listed Profile's popover row shows besides its menu label, in item order
    /// (task 045.01).
    pub profiles: Vec<ProfileInfo>,
}

/// A listed Profile's popover row (task 045.01): its plain label, the Default flag and its
/// second line. `line` holds the server host and the username: it is drawn, never logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileInfo {
    /// The Profile.
    pub id: ProfileId,
    /// The row's visible text, written with the plain name (no `★`): `<name>` (the active row
    /// too, task 045.04) or `Cancel reconnect <name>`.
    pub shown: String,
    /// The text drawn at the row's trailing edge: `Disconnect` on the active row, else `None`
    /// (task 045.04).
    pub trailing: Option<&'static str>,
    /// Whether it is the Default Profile.
    pub default: bool,
    /// `<host> · <username>` (`text::profile_line`); `None` for an entry without an address.
    pub line: Option<String>,
}

/// Why the Profile list is empty (closed list, task 043).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyKind {
    /// No Profile is stored: the popover offers `Add Profile…`.
    NoProfiles,
    /// The Profiles could not be read.
    Unreadable,
}

/// One labelled value of the status card (closed list, task 043).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardField {
    /// The connected Profile's name.
    Profile,
    /// The assigned IP.
    Ip,
    /// The uptime text (`up 1h 23m`).
    Uptime,
}

/// The status dot of a Profile row (closed list, task 043).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    /// Not connecting, connected or reconnecting.
    Off,
    /// Connecting, waiting for a code, disconnecting or reconnecting.
    Busy,
    /// Connected.
    Up,
}

/// The card's connect/disconnect switch (task 043): a second way to click the item `target`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switch {
    /// Whether it shows on (a Tunnel, a reconnect or a sign-in runs).
    pub on: bool,
    /// Whether it can be flipped: the `enabled` of `target`'s item, `false` without a target.
    pub enabled: bool,
    /// The item a flip clicks.
    pub target: Option<MenuId>,
    /// The visible verb: `Cancel` on the reconnecting Profile's row, `Disconnect` on any other
    /// on target, `Connect` off (task 045.02).
    pub verb: SwitchVerb,
}

/// The card switch's visible verb (closed list, task 045.02).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchVerb {
    /// The switch is off.
    Connect,
    /// The switch is on (a Tunnel or a sign-in).
    Disconnect,
    /// The switch is on the reconnecting Profile's `Cancel reconnect` item.
    Cancel,
}

impl SwitchVerb {
    /// The visible text: `Connect`, `Disconnect` or `Cancel`.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Connect => CONNECT,
            Self::Disconnect => DISCONNECT,
            Self::Cancel => CANCEL,
        }
    }
}

/// Why a Failed card failed (closed list, task 045.02; `UiModel::failure`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    /// The gateway rejected the credentials.
    AuthRejected,
    /// The server certificate did not match the pin, or was not trusted.
    FingerprintChanged,
    /// No Helper is installed.
    HelperMissing,
    /// Any other reason.
    Other,
}

/// The Failed card's action button, drawn in the switch's place (task 045.02).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardAction {
    /// Why the card failed.
    pub kind: FailureKind,
    /// The button's label: the `HelperAction` item's label (`Install Helper…`, or the running
    /// op's text), `Edit Profile…`, `Review fingerprint…` or `Try again`.
    pub label: String,
    /// The item its click clicks; `None` (and disabled) when the Profile is not listed.
    pub target: Option<MenuId>,
    /// Whether it can be clicked: its target item's `enabled`, `false` without a target.
    pub enabled: bool,
    /// Whether its click closes the popover (it opens a window).
    pub closes: bool,
}

/// The popover's status card (task 043). `fields` holds the Profile name and the assigned IP:
/// a `Card` is rendered, never logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// The Connection state's word, one per [`IconKind`] ([`card_title`]).
    pub title: &'static str,
    /// `[Profile, Ip, Uptime]` while connected to a listed Profile (joined with ` · ` they are
    /// the status line); empty otherwise.
    pub fields: Vec<(CardField, String)>,
    /// The connect/disconnect switch.
    pub switch: Switch,
    /// The Profile whose row shows a dot other than [`Dot::Off`], with that dot.
    pub marked: Option<(ProfileId, Dot)>,
    /// The line under the title (task 045.01). `None` when `fields` is non-empty, or when the
    /// status line equals the title and there is no last-connected record of a listed Profile;
    /// `Last connected <ago> · <name>` when the status line equals the title and there is one;
    /// otherwise the status line. Disconnected with the status line equal to the title, a
    /// Profile listed and no switch target (no Default Profile), it is
    /// [`text::NO_DEFAULT_HINT`](super::text::NO_DEFAULT_HINT) (task 045.04). While `Waiting`
    /// or `Attempting` it is `Reconnecting… attempt <n> · next try in <s> s` or
    /// `Reconnecting… attempt <n> · trying now` (task 045.02).
    pub subtitle: Option<String>,
    /// The counter totals while `Connected` of a listed Profile with a reading (task 045.02).
    pub traffic: Option<Totals>,
    /// The subtitle's AccessKit label when it differs from the subtitle: `Reconnecting…
    /// attempt <n>` while `Waiting` or `Attempting` (task 045.02).
    pub subtitle_label: Option<String>,
    /// The Failed card's action button, drawn in the switch's place (task 045.02; the closed
    /// table of `UiModel::failure`).
    pub action: Option<CardAction>,
}

/// The card's title for `icon` (closed table, task 043).
#[must_use]
pub const fn card_title(icon: IconKind) -> &'static str {
    match icon {
        IconKind::Disconnected => "Disconnected",
        IconKind::Connecting => "Connecting",
        IconKind::Connected => "Connected",
        IconKind::Reconnecting => "Reconnecting",
        IconKind::Error => "Error",
    }
}

impl View {
    /// The item with `id`, as `(enabled, checked, label)`.
    #[must_use]
    pub fn item(&self, id: MenuId) -> Option<(bool, bool, &str)> {
        self.items.iter().find_map(|i| match i {
            ItemSpec::Item {
                id: item_id,
                label,
                enabled,
                checked,
            } if *item_id == id => Some((*enabled, *checked, label.as_str())),
            _ => None,
        })
    }

    /// Everything but the status and traffic texts (task 027) and the card (task 043), for
    /// telling a label-only change from a structural one; a change of [`View::hint`] is
    /// structural (task 024).
    #[must_use]
    pub fn same_structure(&self, other: &Self) -> bool {
        self.hint == other.hint
            && self.items.len() == other.items.len()
            && self
                .items
                .iter()
                .zip(&other.items)
                .all(|(a, b)| match (a, b) {
                    (
                        ItemSpec::Item {
                            id: MenuId::Status, ..
                        },
                        ItemSpec::Item {
                            id: MenuId::Status, ..
                        },
                    )
                    | (
                        ItemSpec::Item {
                            id: MenuId::Traffic,
                            ..
                        },
                        ItemSpec::Item {
                            id: MenuId::Traffic,
                            ..
                        },
                    ) => true,
                    _ => a == b,
                })
    }
}
