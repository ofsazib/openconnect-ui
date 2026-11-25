//! The tray's state model: the menu it shows and what each menu event does.

/// The id of the "Quit" menu item.
pub const QUIT_ID: &str = "quit";

/// One menu item as the tray renders it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuItemSpec {
    /// Stable id, sent back in menu events.
    pub id: &'static str,
    /// Visible label.
    pub label: &'static str,
}

/// What the event loop does after a menu event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Nothing.
    None,
    /// Leave the event loop and exit with this status.
    Exit(u8),
}

const ITEMS: [MenuItemSpec; 1] = [MenuItemSpec {
    id: QUIT_ID,
    label: "Quit",
}];

/// The tray's one state value.
#[derive(Debug, Clone, Copy, Default)]
pub struct TrayModel;

impl TrayModel {
    /// The menu items, in order.
    #[must_use]
    pub fn items(self) -> &'static [MenuItemSpec] {
        &ITEMS
    }

    /// Maps a menu event id to its effect: `quit` exits with status 0; every other id does nothing.
    #[must_use]
    pub fn on_menu_event(self, id: &str) -> Effect {
        match id {
            QUIT_ID => Effect::Exit(0),
            _ => Effect::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_holds_only_quit() {
        assert_eq!(
            TrayModel.items(),
            [MenuItemSpec {
                id: "quit",
                label: "Quit"
            }]
        );
    }

    #[test]
    fn quit_item_exits_with_status_0() {
        assert_eq!(TrayModel.on_menu_event("quit"), Effect::Exit(0));
    }

    #[test]
    fn unknown_menu_id_does_nothing() {
        for id in ["TestOnlyItemXyz", "", "Quit", "quit ", "1"] {
            assert_eq!(TrayModel.on_menu_event(id), Effect::None, "{id:?}");
        }
    }
}
