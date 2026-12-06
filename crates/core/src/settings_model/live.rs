//! The live connection data the Settings window draws (task 045): the sidebar's connection card,
//! the selected Profile's state line, uptime and Connect/Disconnect button. Built from the menu's
//! [`View`] ([`LiveCard::of`]), the same values the popover draws; no OS call, no egui.

use crate::profile::ProfileId;
use crate::ui_model::{CardField, Dot, IconKind, ItemSpec, MenuId, View};

use super::text;

/// The detail pane's Connect/Disconnect button (task 045).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectButton {
    /// `Connect` or `Disconnect` (closed list).
    pub label: &'static str,
    /// Whether it can be clicked: the Profile item's `enabled`.
    pub enabled: bool,
    /// The menu item a click sends.
    pub target: MenuId,
}

/// The menu's connection state as the Settings window draws it. It holds the Profile name and
/// the assigned IP: it is drawn, never logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveCard {
    /// The Connection state's word ([`crate::ui_model::card_title`]).
    pub title: &'static str,
    /// The icon kind.
    pub icon: IconKind,
    /// The status line (today's wording).
    pub status: String,
    /// The card's fields: `[Profile, Ip, Uptime]` while connected to a listed Profile.
    pub fields: Vec<(CardField, String)>,
    /// The Profile whose dot is not [`Dot::Off`], with that dot.
    pub marked: Option<(ProfileId, Dot)>,
    /// Each Profile item: its id, `enabled` and `checked`.
    items: Vec<(ProfileId, bool, bool)>,
}

impl LiveCard {
    /// The live card of the menu's `view`.
    #[must_use]
    pub fn of(view: &View) -> Self {
        let items = view
            .items
            .iter()
            .filter_map(|i| match i {
                ItemSpec::Item {
                    id: MenuId::Profile(p),
                    enabled,
                    checked,
                    ..
                } => Some((*p, *enabled, *checked)),
                _ => None,
            })
            .collect();
        Self {
            title: view.card.title,
            icon: view.icon,
            status: view.status.clone(),
            fields: view.card.fields.clone(),
            marked: view.card.marked,
            items,
        }
    }

    /// The value of the card field `f`.
    #[must_use]
    pub fn field(&self, f: CardField) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| *k == f)
            .map(|(_, v)| v.as_str())
    }

    /// The dot of `id`'s row: the marked dot for the marked Profile, else [`Dot::Off`].
    #[must_use]
    pub fn dot(&self, id: ProfileId) -> Dot {
        self.marked
            .filter(|(m, _)| *m == id)
            .map_or(Dot::Off, |(_, d)| d)
    }

    /// The Connect/Disconnect button for `selected` (closed table): the Profile item checked →
    /// `Disconnect`; listed and not checked → `Connect`; `enabled` is the item's. `None` with no
    /// selection or when the menu has no item for it (a draft, a Profile not yet listed).
    #[must_use]
    pub fn connect_button(&self, selected: Option<ProfileId>) -> Option<ConnectButton> {
        let id = selected?;
        let (_, enabled, checked) = *self.items.iter().find(|(p, _, _)| *p == id)?;
        Some(ConnectButton {
            label: if checked {
                text::DISCONNECT
            } else {
                text::CONNECT
            },
            enabled,
            target: MenuId::Profile(id),
        })
    }

    /// The detail pane's state line for `selected` (closed table, by its dot): `Up` →
    /// `Connected · <IP>` (`Connected` without an IP field); `Busy` → the status line; `Off` or
    /// no selection → [`text::NOT_CONNECTED`].
    #[must_use]
    pub fn state_line(&self, selected: Option<ProfileId>) -> String {
        match selected.map(|id| self.dot(id)) {
            Some(Dot::Up) => match self.field(CardField::Ip) {
                Some(ip) => format!("{} · {ip}", self.title),
                None => self.title.to_owned(),
            },
            Some(Dot::Busy) => self.status.clone(),
            Some(Dot::Off) | None => text::NOT_CONNECTED.to_owned(),
        }
    }

    /// The uptime of `selected` while it is connected (`Up`), else `None`.
    #[must_use]
    pub fn uptime(&self, selected: Option<ProfileId>) -> Option<&str> {
        match selected.map(|id| self.dot(id)) {
            Some(Dot::Up) => self.field(CardField::Uptime),
            Some(Dot::Busy | Dot::Off) | None => None,
        }
    }

    /// The sidebar card's first line: the title, with ` · <Profile>` when the card names one.
    #[must_use]
    pub fn headline(&self) -> String {
        match self.field(CardField::Profile) {
            Some(name) => format!("{} · {name}", self.title),
            None => self.title.to_owned(),
        }
    }
}

impl LiveCard {
    /// A card with no connection data: `Disconnected`, no status, no fields, no Profile item
    /// (the Settings window before the menu has a view, and its tests).
    #[must_use]
    pub fn empty() -> Self {
        Self {
            title: crate::ui_model::card_title(IconKind::Disconnected),
            icon: IconKind::Disconnected,
            status: String::new(),
            fields: Vec::new(),
            marked: None,
            items: Vec::new(),
        }
    }
}
