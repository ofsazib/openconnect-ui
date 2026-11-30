//! What the tray renders: the icon kind and frame, and the menu items in order.

use super::MenuId;
use crate::hotkey::Shortcut;

/// The menu-bar icon (closed list, FR-MENU-001).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconKind {
    /// An outline ring.
    Disconnected,
    /// An outline ring alternating with a dot ring every 500 ms.
    Connecting,
    /// A filled ring.
    Connected,
    /// A dashed ring: the Reconnect policy is waiting or attempting (task 010).
    Reconnecting,
    /// A ring with a slash.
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

    /// Everything but the status and traffic texts (task 027), for telling a label-only change
    /// from a structural one; a change of [`View::hint`] is structural (task 024).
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
