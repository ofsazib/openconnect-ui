//! The Settings window's egui view (task 011): draws a [`SettingsView`] and the editor's
//! [`FormEdit`], and returns the messages the user's input made. A text field edits its buffer
//! in place only when the state hands it over as [`Text::Edit`] / [`Secret::Edit`]; a
//! [`Text::Show`] / [`Secret::Show`] field gets egui a read-only `&str` (not mutable, not
//! interactive, no AccessKit `SetValue`). Every other input becomes a [`SettingsMsg`].
//!
//! Every control has an AccessKit label (its visible label, through `labelled_by`, or its button
//! text; the add button is labelled `Add Profile`). Return in a text field of the editor sends
//! `Save`; in a prompt, Return answers its default button and Escape answers `Cancel`.
//!
//! Layout (task 045, the redesign canvas): the sidebar (task 042; tabs in task 027), 240 points,
//! on the left: the app mark, `OpenConnect UI` and the version; four buttons in
//! [`text::SECTIONS`] order, `Profiles`, `Trusted`, `History`, `General`, each its name (the
//! AccessKit label) and, for `Profiles` and `Trusted`, a count (the AccessKit description);
//! arrow keys move focus between them and Tab goes on to the section; at the bottom the live
//! connection card ([`LiveCard`]: a dot, `<state> · <Profile>`, the uptime). The section beside
//! it (closed list):
//!
//! - `Profiles`: the banner; the Profile list, 340 points (`Profiles` and `<n> profiles`, the
//!   `Search profiles` field ([`SettingsMsg::Search`]), the rows: each a status dot, the name,
//!   the server in monospace and, for the connected Profile, the state as a badge, truncated to
//!   the column with the full name and server on hover; the Default Profile's row has a `★`
//!   label with the AccessKit label `default`; then, pinned to the column's bottom,
//!   `Duplicate`, `Delete`, `Import…` and `Add Profile`, which comes first in Tab order) or,
//!   with no Profile and no selection, the empty state ([`text::EMPTY_STATE`], `Add Profile`
//!   and `Import…`); then the detail pane: the header (the name at 24 points, the state line
//!   ([`LiveCard::state_line`]), the protocol and the server; each truncated with the full text
//!   on hover), `Edit` (moves focus to the `Name` field) and the Connect/Disconnect button
//!   ([`LiveCard::connect_button`]: the selected Profile's menu-item click, returned in
//!   [`SettingsFrame::menu`]); the Uptime and Reconnect policy cards; the editor as grouped
//!   rows (connection fields, the password rows with `In Keychain`, then Routing, DNS and kill
//!   switch under their capital captions), then `Save`, `Revert`, `Make Default` and the note.
//! - `Trusted` (task 023): the title `Trusted networks` and one group: the rows (AccessKit
//!   `Trusted network <n>`), the `Network name` field with `+` (labelled `Add trusted network`;
//!   its inline error is the field's AccessKit description), `Add current network`, `Remove`
//!   (labelled `Remove trusted network`) and the `Disconnect when I join a trusted network`
//!   toggle; under it, while the view has a note, `Needs Location access to see Wi-Fi names`
//!   with `Open Privacy Settings…`. Greyed rows are drawn disabled.
//! - `History` (task 027): the title, `Clear History`, the note, and a group with a grid: the
//!   header row [`HISTORY_HEADERS`] and one row per session, newest first, in a vertical scroll
//!   area.
//! - `General`: the title; the STARTUP group: the `Open at login` toggle, its status note, the
//!   `Open Login Items…` button (approval pending only) and the inline error (task 021), the
//!   `Show in Dock while a window is open` toggle and its inline error (task 046), the
//!   `Connect on launch` toggle, its `Connects <name> when the app starts` note and its inline
//!   error (task 022), each toggle with its hint ([`text::LOGIN_HINT`], [`text::DOCK_HINT`],
//!   [`text::LAUNCH_HINT`]); the SHORTCUT AND TOOLS group: the `Toggle VPN shortcut` recorder
//!   with its hint ([`text::SHORTCUT_HINT`]), its `Clear` and its message (task 024), and the
//!   `Command-line tool` row (task 036); then a line with the note `Closing this window keeps
//!   OpenConnect UI running in the menu bar.` (task 046) and `Uninstall OpenConnect UI…`
//!   (task 029.01; drawn by [`draw_window`] only when the Helper install is set up, disabled
//!   while a Helper op runs).
//!
//! The modals are drawn in every section: the unsaved-changes and confirm prompts, the import
//! sheet, and the `Clear History` confirm (the question and the buttons `Clear History` and
//! `Cancel`; Return and Escape answer `Cancel`).
//!
//! The window's booleans are toggles ([`Toggle`], closed list): `Open at login`,
//! `Connect on launch`, `Show in Dock while a window is open`, `Disconnect when I join a trusted network`, `Remember password`,
//! `Kill switch` and `Allow local network`; each is an AccessKit switch (`Role::Switch`)
//! labelled with its visible text, whose toggled state is its value. The import preview's
//! per-row boxes stay check boxes.
//!
//! The Routing section (task 025) follows the password rows: a radio group (`Routing: Use the
//! server's routes` / `Routing: Only these networks`), the `Only these networks` list (drawn only
//! for `Only`) and the `Also route these networks` list. Each row is a text field labelled
//! `<list>, network <n>` (its inline error is also its AccessKit description) with a `Remove`
//! button labelled `Remove network <n> from <list>`; each list has an `Add network` button
//! labelled `Add network to <list>`.
//!
//! The DNS section (task 026) follows Routing: a radio group (`DNS: Use the server's DNS` /
//! `DNS: Use these DNS servers`); for `Use these DNS servers` only, the `DNS servers` list (rows
//! `DNS servers, server <n>`, `Remove server <n> from DNS servers`, `Add server` labelled `Add
//! server to DNS servers`), the `Search domains` list (rows `Search domains, domain <n>`,
//! `Remove domain <n> from Search domains`, `Add domain` labelled `Add domain to Search
//! domains`) and the help text [`text::DNS_HELP`]. A row's inline error is also its AccessKit
//! description.
//!
//! The kill-switch section (task 032) follows DNS: the `Kill switch` toggle with the note
//! [`KILL_SWITCH_NOTE`] and the `Allow local network` toggle (enabled only while `Kill switch`
//! is on) with the note [`ALLOW_LAN_NOTE`].
//!
//! The Helper row (task 029, [`helper_row`]) is drawn above the sidebar and the section, in
//! every section: the label
//! `Helper: <status>`, then `Install…` or `Update…` and `Remove…` as the row view lists them
//! (disabled while an op runs), then the failure note. Each button's AccessKit label is its text.
//!
//! The password and TOTP secret rows (task 042): while one is stored and `Change` was not
//! clicked, the row is its label, `In Keychain` and `Change` (AccessKit `Change password` /
//! `Change TOTP secret`), with no field and nothing of the secret; otherwise the masked field,
//! with `Cancel` (AccessKit `Cancel password change` / `Cancel TOTP secret change`) under it
//! after `Change`. Each field edits a [`PasswordBuffer`] through [`SecretText`]; after each
//! frame its undo history is cleared, so egui keeps no earlier copy of the typed text in its
//! memory (Known limit 3 of the task covers the transient input events).

use egui::{Button, Id, Key, Modal, Panel, Response, RichText, ScrollArea, TextEdit, Ui};
use ocui_core::profile::ProfileId;
use ocui_core::profile::{Auth, DnsMode, Protocol, RoutingMode};
use ocui_core::settings_model::SEARCH_MAX;
use ocui_core::settings_model::live::LiveCard;
use ocui_core::settings_model::{
    DnsList, DockView, FormEdit, FormField, GeneralView, HeaderView, HistoryMsg, HistoryView,
    HotkeyMsg, HotkeyView, ImportEdit, ImportMsg, ImportView, LaunchView, PromptChoice, RouteList,
    Secret, SecretKind, SecretRow, SettingsMsg, SettingsTab, SettingsView, Text, TrustedMsg,
    TrustedView, text,
};
use ocui_core::theme::METRICS;
use ocui_core::ui_model::{CardField, Dot, MenuId};

use super::theme::{self, Icon, TextSize, Toggle};

/// The app's name as the sidebar shows it (task 045).
pub const APP_NAME: &str = "OpenConnect UI";
/// The visible text of the list's add button (today's wording, task 045 Q6).
pub const ADD_PROFILE_TEXT: &str = "Add Profile";
/// The AccessKit label of the add button (task 042).
pub const ADD_PROFILE_LABEL: &str = "Add Profile";
/// The width of an editor row's label column (task 045).
const FIELD_LABEL_W: f32 = 150.0;

/// The window title.
pub const TITLE: &str = "OpenConnect UI Settings";
/// The window's inner size at open, in points.
pub const SIZE: [f32; 2] = [1120.0, 720.0];
/// The smallest inner size, in points.
pub const MIN_SIZE: [f32; 2] = [940.0, 560.0];
/// The suffix of the active Profile's row's AccessKit label (task 045: the visible mark is the
/// status dot and the badge). The task writes `● connected`; the row uses U+2022.
pub const ACTIVE_MARK: &str = "• connected";
/// The width of the Profile list, in points.
pub const LIST_WIDTH: f32 = METRICS.list_width;

/// The id of the password field (its undo history is cleared each frame).
#[must_use]
pub fn password_id() -> Id {
    Id::unique("settings_password")
}

/// The id of the TOTP secret field (task 019; its undo history is cleared each frame).
#[must_use]
pub fn totp_id() -> Id {
    Id::unique("settings_totp")
}

/// The id of the import sheet's paste box (its undo history is cleared each frame).
#[must_use]
pub fn paste_id() -> Id {
    Id::unique("settings_import_paste")
}

/// The History table's headers, in column order (task 027). The task writes `↓` / `↑`; egui's
/// bundled fonts have no `U+2193` / `U+2191`, so the headers are `Received` / `Sent` (the menu's
/// counter line keeps the arrows: `AppKit` draws it).
pub const HISTORY_HEADERS: [&str; 6] = ["Profile", "Start", "Duration", "Received", "Sent", "End"];
/// `Clear History` (the button and the confirm's button).
pub const CLEAR_HISTORY: &str = "Clear History";

/// The import sheet's preview headers, in column order.
pub const PREVIEW_HEADERS: [&str; 6] = [
    "Import",
    "Name",
    "Server",
    "Protocol",
    "Username",
    "Auth group",
];
/// The import sheet's `Not imported` headers.
pub const NOT_IMPORTED_HEADERS: [&str; 2] = ["Item", "Reason"];

pub use super::secret_text::SecretText;

/// The drop-down label of a protocol (closed table over [`Protocol`]).
#[must_use]
pub const fn protocol_label(p: Protocol) -> &'static str {
    match p {
        Protocol::Anyconnect => "AnyConnect",
        Protocol::Gp => "GlobalProtect",
        Protocol::Pulse => "Pulse Secure",
        Protocol::Nc => "Juniper Network Connect",
        Protocol::F5 => "F5",
        Protocol::Fortinet => "Fortinet",
        Protocol::Array => "Array",
    }
}

fn error_line(ui: &mut Ui, view: &SettingsView, field: FormField) {
    if let Some(text) = view.error(field) {
        ui.label(RichText::new(text).color(ui.visuals().error_fg_color));
    }
}

/// A single-line text field over `text`: editable for [`Text::Edit`]; for [`Text::Show`] egui
/// gets a copy of the `&str` (immutable buffer), disabled and not interactive.
fn text_field(ui: &mut Ui, id: Id, text: Text<'_>) -> Response {
    match text {
        Text::Edit(buffer) => ui.add(TextEdit::singleline(buffer).id(id)),
        Text::Show(shown) => {
            let mut shown = shown;
            ui.add_enabled(
                false,
                TextEdit::singleline(&mut shown).id(id).interactive(false),
            )
        }
    }
}

/// A labelled single-line text field; `true` when Return left it (submit).
fn text_row(
    ui: &mut Ui,
    view: &SettingsView,
    label: &str,
    field: FormField,
    text: Text<'_>,
) -> bool {
    let id = Id::unique(("settings_field", label));
    let r = ui
        .horizontal(|ui| {
            let c = theme::color(theme::current(ui).secondary_text);
            let l = ui.add_sized(
                egui::vec2(FIELD_LABEL_W, 28.0),
                egui::Label::new(RichText::new(label).color(c)).truncate(),
            );
            text_field(ui, id, text).labelled_by(l.id)
        })
        .inner;
    // Task 045: after `Edit`, the `Name` field takes the focus and scrolls into view, once.
    if id == name_id() && ui.data_mut(|d| d.remove_temp::<bool>(edit_key())).is_some() {
        r.request_focus();
        r.scroll_to_me(Some(egui::Align::Center));
    }
    error_line(ui, view, field);
    submitted(ui, &r)
}

/// A masked field over `secret` with egui id `id`, by the same rule as [`text_field`].
fn password_field(ui: &mut Ui, id: Id, hint: &str, secret: Secret<'_>) -> Response {
    match secret {
        Secret::Edit(buffer) => ui.add(
            TextEdit::singleline(&mut SecretText(buffer))
                .password(true)
                .id(id)
                .hint_text(hint),
        ),
        Secret::Show(buffer) => {
            let mut shown = buffer.as_str();
            ui.add_enabled(
                false,
                TextEdit::singleline(&mut shown)
                    .password(true)
                    .id(id)
                    .hint_text(hint)
                    .interactive(false),
            )
        }
    }
}

/// Clears the undo history of the text field `id`, so egui keeps no earlier copy of its text.
fn clear_undo(ui: &Ui, id: Id) {
    if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), id) {
        state.clear_undoer();
        state.store(ui.ctx(), id);
    }
}

fn submitted(ui: &Ui, r: &Response) -> bool {
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn tooltip(r: Response, text: Option<&'static str>) -> Response {
    match text {
        Some(t) => r.on_disabled_hover_text(t),
        None => r,
    }
}

/// The sidebar (tasks 042, 045): the app mark, `OpenConnect UI` and the version; one item per
/// section in [`text::SECTIONS`] order, each its name and, for Profiles and Trusted, a count
/// on its right (AccessKit label the name only, the count its description); a click on
/// another section sends `Tab`; at the bottom the live connection card (a dot, the headline
/// and the uptime).
fn sidebar(ui: &mut Ui, view: &SettingsView, live: &LiveCard, out: &mut Vec<SettingsMsg>) {
    let p = theme::current(ui);
    let tab = view.history.tab;
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        theme::app_mark(ui, 32.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(theme::sized(APP_NAME, TextSize::Subtitle).color(theme::color(p.text)));
            ui.label(
                RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .small()
                    .color(theme::color(p.secondary_text)),
            );
        });
    });
    ui.add_space(16.0);
    for (t, label) in text::SECTIONS {
        let count = match t {
            SettingsTab::Profiles => Some(view.total),
            SettingsTab::Trusted => Some(view.trusted.rows.len()),
            SettingsTab::History | SettingsTab::General => None,
        };
        let r = nav_item(ui, tab == t, label, count);
        if r.clicked() && tab != t {
            out.push(SettingsMsg::Tab(t));
        }
    }
    let card_h = 64.0;
    let room = ui.available_height() - card_h - 12.0;
    if room > 0.0 {
        ui.add_space(room);
    }
    live_card(ui, live);
}

/// One sidebar item (task 045): 40 points high, the selected one filled; its AccessKit node is
/// a `Button` labelled `label`, `toggled` when selected, with the count as its description.
fn nav_item(ui: &mut Ui, selected: bool, label: &str, count: Option<usize>) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), METRICS.control_h),
        egui::Sense::click(),
    );
    let owned = label.to_owned();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, owned.clone())
    });
    if let Some(n) = count {
        ui.ctx()
            .accesskit_node_builder(response.id, |b| b.set_description(n.to_string()));
    }
    if ui.is_rect_visible(rect) {
        let p = theme::current(ui);
        let radius = f32::from(METRICS.corner_radius);
        if selected || response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(rect, radius, theme::color(p.nav_selected_bg));
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                radius,
                egui::Stroke::new(2.0, theme::color(p.accent)),
                egui::StrokeKind::Inside,
            );
        }
        let (ink, rich) = if selected {
            (p.strong_text, theme::strong(label))
        } else {
            (p.nav_text, RichText::new(label))
        };
        let g = egui::WidgetText::from(rich.color(theme::color(ink))).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            rect.width() - 48.0,
            egui::TextStyle::Body,
        );
        let y = rect.center().y - g.size().y / 2.0;
        ui.painter()
            .galley(egui::pos2(rect.left() + 12.0, y), g, theme::color(ink));
        if let Some(n) = count {
            let c = theme::color(p.secondary_text);
            let g = egui::WidgetText::from(RichText::new(n.to_string()).small().color(c))
                .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Small);
            let at = egui::pos2(
                rect.right() - 12.0 - g.size().x,
                rect.center().y - g.size().y / 2.0,
            );
            ui.painter().galley(at, g, c);
        }
    }
    response
}

/// The sidebar's live connection card (task 045): the state dot, the headline (`Connected ·
/// Work`) and the uptime while connected.
fn live_card(ui: &mut Ui, live: &LiveCard) {
    let p = theme::current(ui);
    theme::card(ui, p.group_bg, p.separator, egui::Margin::same(12), |ui| {
        ui.horizontal(|ui| {
            theme::status_dot(
                ui,
                super::popover_view::state_dot_color(p, live.icon),
                METRICS.dot,
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(
                    egui::Label::new(
                        theme::sized(live.headline(), TextSize::Small).color(theme::color(p.text)),
                    )
                    .truncate(),
                );
                if let Some(u) = live.field(CardField::Uptime) {
                    ui.label(theme::mono(u).color(theme::color(p.secondary_text)));
                }
            });
        });
    });
}

/// The History tab (task 027): the title, `Clear History`, the note and the table.
fn history(ui: &mut Ui, h: &HistoryView, out: &mut Vec<SettingsMsg>) {
    section_title(ui, "History");
    if ui
        .add_enabled(h.clear_enabled, theme::secondary_button(ui, CLEAR_HISTORY))
        .clicked()
    {
        out.push(SettingsMsg::History(HistoryMsg::ClearClicked));
    }
    if let Some(note) = h.note {
        ui.label(RichText::new(note).color(theme::color(theme::current(ui).secondary_text)));
    }
    ui.add_space(METRICS.row_spacing);
    theme::group(ui, |ui| {
        ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("settings_history")
                .striped(false)
                .spacing(egui::vec2(16.0, 8.0))
                .show(ui, |ui| {
                    headers(ui, &HISTORY_HEADERS);
                    for row in &h.rows {
                        for cell in [
                            &row.profile,
                            &row.start,
                            &row.duration,
                            &row.bytes_in,
                            &row.bytes_out,
                            &row.end,
                        ] {
                            ui.label(cell);
                        }
                        ui.end_row();
                    }
                });
        });
    });
}

/// A section's title (task 045): 24 points, semibold.
fn section_title(ui: &mut Ui, title: &str) {
    let c = theme::color(theme::current(ui).text);
    ui.label(theme::sized(title, TextSize::Display).color(c));
    ui.add_space(METRICS.row_spacing);
}

/// The `Clear History` confirm (task 027): Return and Escape answer `Cancel`.
fn clear_confirm(ui: &mut Ui, h: &HistoryView, out: &mut Vec<SettingsMsg>) {
    let Some(question) = &h.confirm else {
        return;
    };
    let modal = Modal::new(Id::unique("settings_history_confirm")).show(ui.ctx(), |ui| {
        ui.label(question);
        ui.horizontal(|ui| {
            if ui.button(CLEAR_HISTORY).clicked() {
                out.push(SettingsMsg::History(HistoryMsg::ConfirmClear));
            }
            if ui.button("Cancel").clicked() {
                out.push(SettingsMsg::History(HistoryMsg::CancelClear));
            }
        });
    });
    let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
    if out.is_empty() && (escape || enter || modal.should_close()) {
        out.push(SettingsMsg::History(HistoryMsg::CancelClear));
    }
}

/// The General section's STARTUP group (task 045): `Open at login`, its note,
/// `Open Login Items…` and the inline error (task 021), `Show in Dock while a window is open`
/// and its inline error (task 046), `Connect on launch`, its note and error (task 022); each
/// switch with its hint.
fn general(ui: &mut Ui, view: &SettingsView, out: &mut Vec<SettingsMsg>) {
    let (g, launch): (&GeneralView, &LaunchView) = (&view.general, &view.launch);
    let p = theme::current(ui);
    let note = |ui: &mut Ui, t: &str| {
        ui.label(
            RichText::new(t)
                .small()
                .color(theme::color(p.secondary_text)),
        );
    };
    let mut on = g.checked;
    if ui
        .add_enabled(
            g.enabled,
            Toggle::new(&mut on, text::OPEN_AT_LOGIN).hint(text::LOGIN_HINT),
        )
        .changed()
    {
        out.push(SettingsMsg::SetOpenAtLogin(on));
    }
    if let Some(n) = g.note {
        note(ui, n);
    }
    if g.open_login_items
        && ui
            .add(theme::secondary_button(ui, text::OPEN_LOGIN_ITEMS))
            .clicked()
    {
        out.push(SettingsMsg::OpenLoginItems);
    }
    if let Some(error) = &g.error {
        ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
    }
    theme::row_separator(ui);
    dock_toggle(ui, &view.dock, out);
    theme::row_separator(ui);
    let mut on = launch.checked;
    if ui
        .add_enabled(
            launch.enabled,
            Toggle::new(&mut on, text::CONNECT_ON_LAUNCH).hint(text::LAUNCH_HINT),
        )
        .changed()
    {
        out.push(SettingsMsg::SetConnectOnLaunch(on));
    }
    if let Some(n) = &launch.text {
        note(ui, n);
    }
    if let Some(error) = &launch.error {
        ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
    }
}

/// The `Show in Dock while a window is open` toggle (task 046) with its hint, and its inline
/// error (its note, [`text::DOCK_NOTE`], is the General section's footer line, task 045).
fn dock_toggle(ui: &mut Ui, dock: &DockView, out: &mut Vec<SettingsMsg>) {
    let mut on = dock.checked;
    if ui
        .add_enabled(
            dock.enabled,
            Toggle::new(&mut on, text::SHOW_IN_DOCK).hint(text::DOCK_HINT),
        )
        .changed()
    {
        out.push(SettingsMsg::SetShowInDock(on));
    }
    if let Some(error) = &dock.error {
        ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
    }
}

/// Whether the list scrolls `row` into view this frame (task 046): `reveal` names `row` with a
/// number other than `last`, the number the list last scrolled for.
#[must_use]
pub fn reveal_due(last: Option<u64>, reveal: Option<(ProfileId, u64)>, row: ProfileId) -> bool {
    reveal.is_some_and(|(id, n)| id == row && last != Some(n))
}

/// The egui temp-memory key of the last reveal number the Profile list scrolled for.
fn reveal_key() -> Id {
    Id::unique("ocui_profile_reveal")
}

/// The `Command-line tool` row (task 036): the label, the `ln -s` command (selectable text,
/// monospace) and `Copy`, which puts the command on the clipboard; without a command, the note
/// and no button.
fn cli_tool(ui: &mut Ui, command: Option<&str>) {
    use ocui_core::settings_model::text::{CLI_COPY, CLI_TOOL, CLI_TOOL_NOTE};
    let p = theme::current(ui);
    ui.label(CLI_TOOL);
    match command {
        Some(cmd) => {
            ui.horizontal(|ui| {
                ui.add(
                    egui::Label::new(theme::mono(cmd).color(theme::color(p.secondary_text)))
                        .selectable(true)
                        .truncate(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(theme::secondary_button(ui, CLI_COPY).min_size(egui::vec2(0.0, 36.0)))
                        .clicked()
                    {
                        ui.ctx().copy_text(cmd.to_owned());
                    }
                });
            });
        }
        None => {
            ui.label(
                RichText::new(CLI_TOOL_NOTE)
                    .small()
                    .color(theme::color(p.secondary_text)),
            );
        }
    }
}

/// The `Toggle VPN shortcut` recorder (task 024): the label and its hint
/// ([`text::SHORTCUT_HINT`], task 045), the field (a button: click to record; AccessKit label
/// `Toggle VPN shortcut`, value the stored shortcut in words), `Clear` (AccessKit label `Clear
/// shortcut`) and the message.
fn recorder(ui: &mut Ui, view: &HotkeyView, out: &mut Vec<SettingsMsg>) {
    use ocui_core::settings_model::hotkey::{CLEAR, CLEAR_LABEL, LABEL};
    let p = theme::current(ui);
    ui.horizontal(|ui| {
        let l = ui
            .vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let l = ui.label(LABEL);
                ui.label(
                    RichText::new(text::SHORTCUT_HINT)
                        .small()
                        .color(theme::color(p.secondary_text)),
                );
                l
            })
            .inner;
        ui.add_space((ui.available_width() - 200.0).max(0.0));
        let field = ui
            .add_enabled(
                view.record_enabled,
                Button::selectable(view.recording, theme::mono(view.field.as_str()))
                    .min_size(egui::vec2(0.0, 36.0)),
            )
            .labelled_by(l.id);
        let value = view.accessible_value.clone();
        ui.ctx().accesskit_node_builder(field.id, |b| {
            b.set_label(LABEL);
            if let Some(v) = value {
                b.set_value(v);
            }
        });
        if field.clicked() {
            out.push(SettingsMsg::Hotkey(HotkeyMsg::Record));
        }
        let clear = ui.add_enabled(view.clear_enabled, theme::secondary_button(ui, CLEAR));
        ui.ctx()
            .accesskit_node_builder(clear.id, |b| b.set_label(CLEAR_LABEL));
        if clear.clicked() {
            out.push(SettingsMsg::Hotkey(HotkeyMsg::Clear));
        }
    });
    if let Some(m) = &view.message {
        ui.label(RichText::new(m).color(ui.visuals().error_fg_color));
    }
}

/// The Trusted section (tasks 023, 042; module docs).
fn trusted(ui: &mut Ui, view: &TrustedView, out: &mut Vec<SettingsMsg>) {
    section_title(ui, text::TRUSTED_NETWORKS);
    theme::group(ui, |ui| trusted_body(ui, view, out));
    if let Some(note) = view.note {
        ui.add_space(METRICS.row_spacing);
        ui.horizontal(|ui| {
            ui.label(RichText::new(note).color(theme::color(theme::current(ui).secondary_text)));
            if ui
                .add(theme::secondary_button(ui, text::OPEN_PRIVACY))
                .clicked()
            {
                out.push(SettingsMsg::Trusted(TrustedMsg::OpenPrivacy));
            }
        });
    }
}

/// The section's controls (rows, name field, buttons, toggle).
fn trusted_body(ui: &mut Ui, view: &TrustedView, out: &mut Vec<SettingsMsg>) {
    for (i, row) in view.rows.iter().enumerate() {
        let r = ui.add_enabled(
            view.rows_enabled,
            egui::Button::selectable(view.selected == Some(i), row.as_str()),
        );
        let label = text::trusted_row_label(i + 1);
        ui.ctx()
            .accesskit_node_builder(r.id, |b| b.set_label(label));
        if r.clicked() {
            out.push(SettingsMsg::Trusted(TrustedMsg::Select(i)));
        }
    }
    ui.horizontal(|ui| {
        let l = ui.label(text::NETWORK_NAME);
        let mut input = view.input.clone();
        let field = ui
            .add_enabled(
                view.add,
                TextEdit::singleline(&mut input).id(Id::unique("settings_trusted_name")),
            )
            .labelled_by(l.id);
        if let Some(e) = &view.error {
            let e = e.clone();
            ui.ctx()
                .accesskit_node_builder(field.id, |b| b.set_description(e));
        }
        if field.changed() {
            out.push(SettingsMsg::Trusted(TrustedMsg::Edit(input)));
        }
        let add = ui.add_enabled(view.add, Button::new("+"));
        ui.ctx()
            .accesskit_node_builder(add.id, |b| b.set_label(text::ADD_TRUSTED));
        let add = tooltip(add, view.add_tooltip);
        if add.clicked() || submitted(ui, &field) {
            out.push(SettingsMsg::Trusted(TrustedMsg::Add));
        }
    });
    ui.horizontal(|ui| {
        if ui
            .add_enabled(view.add_current, Button::new(text::ADD_CURRENT))
            .clicked()
        {
            out.push(SettingsMsg::Trusted(TrustedMsg::AddCurrent));
        }
        let remove = ui.add_enabled(view.remove, Button::new(text::REMOVE));
        ui.ctx()
            .accesskit_node_builder(remove.id, |b| b.set_label(text::REMOVE_TRUSTED));
        if remove.clicked() {
            out.push(SettingsMsg::Trusted(TrustedMsg::Remove));
        }
    });
    if let Some(error) = &view.error {
        ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
    }
    let mut on = view.checked;
    if ui
        .add_enabled(
            view.checkbox,
            Toggle::new(&mut on, text::DISCONNECT_ON_TRUSTED),
        )
        .changed()
    {
        out.push(SettingsMsg::Trusted(TrustedMsg::SetDisconnect(on)));
    }
}

/// The Default Profile's `★`, painted (egui's bundled font has no U+2605), one text line high,
/// with the AccessKit label `default`.
fn default_star(ui: &mut Ui) -> Response {
    let h = ui.text_style_height(&egui::TextStyle::Body);
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(h), egui::Sense::hover());
    let c = rect.center();
    let (outer, inner) = (h * 0.48, h * 0.2);
    let point = |i: u8, r: f32| {
        let a = -std::f32::consts::FRAC_PI_2 + f32::from(i) * std::f32::consts::PI / 5.0;
        c + egui::vec2(a.cos() * r, a.sin() * r)
    };
    let color = ui.visuals().text_color();
    let painter = ui.painter();
    let inner_ring: Vec<egui::Pos2> = (0..5).map(|k| point(2 * k + 1, inner)).collect();
    for k in 0..5u8 {
        let tip = point(2 * k, outer);
        let left = point((2 * k + 9) % 10, inner);
        let right = point(2 * k + 1, inner);
        painter.add(egui::Shape::convex_polygon(
            vec![tip, right, left],
            color,
            egui::Stroke::NONE,
        ));
    }
    painter.add(egui::Shape::convex_polygon(
        inner_ring,
        color,
        egui::Stroke::NONE,
    ));
    ui.ctx().accesskit_node_builder(response.id, |b| {
        b.set_role(egui::accesskit::Role::Image);
        b.set_label(text::DEFAULT_LABEL);
    });
    response
}

/// The height of the Profile list's pinned footer: `Duplicate`, `Delete`, `Import…` over
/// `Add Profile`, with the line above them.
const LIST_FOOTER_H: f32 = 12.0 + 36.0 + 8.0 + 44.0 + 12.0;

/// The Profile list (task 045): its pinned footer first (so `Add Profile` follows the sidebar
/// in Tab order), then the title and the count, the search field and the rows.
fn list_pane(ui: &mut Ui, view: &SettingsView, live: &LiveCard, out: &mut Vec<SettingsMsg>) {
    let full = ui.available_rect_before_wrap();
    let footer = egui::Rect::from_min_max(
        egui::pos2(full.left(), full.bottom() - LIST_FOOTER_H),
        full.max,
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(footer), |ui| {
        list_footer(ui, view, out);
    });
    let top = egui::Rect::from_min_max(full.min, egui::pos2(full.right(), footer.top()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(top), |ui| {
        let p = theme::current(ui);
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(theme::sized("Profiles", TextSize::Title).color(theme::color(p.text)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(text::profiles_count(view.total))
                        .small()
                        .color(theme::color(p.secondary_text)),
                );
            });
        });
        ui.add_space(12.0);
        search_field(ui, view, out);
        ui.add_space(12.0);
        if view.rows.is_empty() && !view.search.is_empty() {
            ui.label(RichText::new(text::NO_MATCH).color(theme::color(p.secondary_text)));
        }
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for row in &view.rows {
                    profile_row(ui, view, live, row, out);
                }
            });
    });
    ui.allocate_rect(full, egui::Sense::hover());
}

/// The list's pinned footer: `Duplicate`, `Delete`, `Import…` over `Add Profile` (registered
/// first, so it follows the sidebar in Tab order).
fn list_footer(ui: &mut Ui, view: &SettingsView, out: &mut Vec<SettingsMsg>) {
    let full = ui.available_rect_before_wrap();
    // `Add Profile` first in Tab order (it follows the sidebar), drawn at the bottom.
    let add_rect = egui::Rect::from_min_max(
        egui::pos2(full.left(), full.bottom() - 12.0 - METRICS.big_button_h),
        egui::pos2(full.right(), full.bottom() - 12.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(add_rect), |ui| {
        let add = theme::dashed_button(ui, view.add, ADD_PROFILE_TEXT, ADD_PROFILE_LABEL);
        if tooltip(add, view.add_tooltip).clicked() {
            out.push(SettingsMsg::Add);
        }
    });
    theme::row_separator(ui);
    ui.add_space(11.0);
    ui.horizontal(|ui| {
        let small =
            |ui: &Ui, t: &str| theme::secondary_button(ui, t).min_size(egui::vec2(0.0, 36.0));
        let dup = ui.add_enabled(view.duplicate, small(ui, "Duplicate"));
        if tooltip(dup, view.duplicate_tooltip).clicked() {
            out.push(SettingsMsg::Duplicate);
        }
        let del = ui.add_enabled(view.delete, small(ui, "Delete"));
        if tooltip(del, view.delete_tooltip).clicked() {
            out.push(SettingsMsg::DeleteClicked);
        }
        let import = ui.add_enabled(view.import, small(ui, "Import…"));
        if tooltip(import, view.import_tooltip).clicked() {
            out.push(SettingsMsg::OpenImport);
        }
    });
    ui.allocate_rect(full, egui::Sense::hover());
}

/// The search field (task 045): placeholder and AccessKit label `Search profiles`, at most
/// [`SEARCH_MAX`] characters; each edit sends `Search`.
fn search_field(ui: &mut Ui, view: &SettingsView, out: &mut Vec<SettingsMsg>) {
    let mut q = view.search.clone();
    let r = ui.add(
        TextEdit::singleline(&mut q)
            .id(Id::unique("settings_search"))
            .hint_text(text::SEARCH_PROFILES)
            .char_limit(SEARCH_MAX)
            .min_size(egui::vec2(ui.available_width(), 0.0))
            .margin(egui::Margin::symmetric(12, 10)),
    );
    ui.ctx()
        .accesskit_node_builder(r.id, |b| b.set_label(text::SEARCH_PROFILES));
    if r.changed() {
        out.push(SettingsMsg::Search(q));
    }
}

/// One Profile row (task 045): the Default Profile's `★` (AccessKit label `default`) on its
/// left, then a button with the status dot, the name (semibold), the server (monospace) and,
/// for the connected Profile, the title as a badge; truncated to the column with the full name
/// and server on hover. Its AccessKit node is a `Button` labelled with the name (with
/// [`ACTIVE_MARK`] for the active Profile), `toggled` when selected.
fn profile_row(
    ui: &mut Ui,
    view: &SettingsView,
    live: &LiveCard,
    row: &ocui_core::settings_model::Row,
    out: &mut Vec<SettingsMsg>,
) {
    ui.horizontal(|ui| {
        if row.default {
            default_star(ui);
        }
        let label = if row.active {
            format!("{} {ACTIVE_MARK}", row.name)
        } else {
            row.name.clone()
        };
        let enabled = view.list;
        let r = ui
            .add_enabled_ui(enabled, |ui| {
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), ROW_H),
                    egui::Sense::click(),
                );
                let on = ui.is_enabled();
                let selected = row.selected;
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, on, selected, label.clone())
                });
                if ui.is_rect_visible(rect) {
                    paint_row(ui, &response, rect, row, live.dot(row.id), live.title);
                }
                response
            })
            .inner;
        let r = r.on_hover_text(format!("{}\n{}", row.name, row.server));
        let last = ui.data(|d| d.get_temp::<u64>(reveal_key()));
        if reveal_due(last, view.reveal, row.id)
            && let Some((_, n)) = view.reveal
        {
            r.scroll_to_me(Some(egui::Align::Center));
            ui.data_mut(|d| d.insert_temp(reveal_key(), n));
        }
        if r.clicked() {
            out.push(SettingsMsg::Select(row.id));
        }
    });
}

/// A Profile row's height (task 045).
pub const ROW_H: f32 = 58.0;

/// Paints a Profile row at `rect` (see [`profile_row`]).
fn paint_row(
    ui: &Ui,
    response: &Response,
    rect: egui::Rect,
    row: &ocui_core::settings_model::Row,
    dot: Dot,
    title: &str,
) {
    let p = theme::current(ui);
    let radius = f32::from(METRICS.row_radius);
    let painter = ui.painter();
    if row.selected {
        painter.rect(
            rect,
            radius,
            theme::color(p.row_selected_bg),
            egui::Stroke::new(1.0, theme::color(p.row_selected_border)),
            egui::StrokeKind::Inside,
        );
    } else if response.hovered() || response.has_focus() {
        painter.rect_filled(rect, radius, theme::color(p.nav_selected_bg));
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            radius,
            egui::Stroke::new(2.0, theme::color(p.accent)),
            egui::StrokeKind::Inside,
        );
    }
    let dot_c = super::popover_view::dot_color(p, dot);
    painter.circle_filled(
        egui::pos2(rect.left() + 12.0 + METRICS.dot / 2.0, rect.center().y),
        METRICS.dot / 2.0,
        dot_c,
    );
    let mut right = rect.right() - 12.0;
    if dot == Dot::Up {
        let g = egui::WidgetText::from(theme::sized(title, TextSize::Caption).color(dot_c))
            .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Body);
        right -= g.size().x;
        painter.galley(
            egui::pos2(right, rect.center().y - g.size().y / 2.0),
            g,
            dot_c,
        );
        right -= 8.0;
    }
    let x = rect.left() + 12.0 + METRICS.dot + 12.0;
    let width = (right - x).max(10.0);
    let name = egui::WidgetText::from(theme::strong(&row.name).color(theme::color(p.text)))
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            width,
            egui::TextStyle::Body,
        );
    let server =
        egui::WidgetText::from(theme::mono(&row.server).color(theme::color(p.secondary_text)))
            .into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                width,
                egui::TextStyle::Monospace,
            );
    let total = name.size().y + 3.0 + server.size().y;
    let top = rect.center().y - total / 2.0;
    let name_h = name.size().y;
    painter.galley(egui::pos2(x, top), name, theme::color(p.text));
    painter.galley(
        egui::pos2(x, top + name_h + 3.0),
        server,
        theme::color(p.secondary_text),
    );
}

/// The empty state (tasks 042, 045): no Profile yet; the text, `Add Profile` and `Import…`
/// (Duplicate and Delete, both disabled without a Profile, are not drawn).
fn empty_state(ui: &mut Ui, view: &SettingsView, out: &mut Vec<SettingsMsg>) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() / 3.0);
        let c = theme::color(theme::current(ui).text);
        ui.label(theme::sized(text::EMPTY_STATE, TextSize::Title).color(c));
        ui.add_space(16.0);
        ui.allocate_ui(egui::vec2(280.0, METRICS.big_button_h), |ui| {
            let add = theme::dashed_button(ui, view.add, ADD_PROFILE_TEXT, ADD_PROFILE_LABEL);
            if tooltip(add, view.add_tooltip).clicked() {
                out.push(SettingsMsg::Add);
            }
        });
        ui.add_space(8.0);
        let import = ui.add_enabled(view.import, theme::secondary_button(ui, "Import…"));
        if tooltip(import, view.import_tooltip).clicked() {
            out.push(SettingsMsg::OpenImport);
        }
    });
}

/// The detail pane's header (tasks 042, 045): the name (24 points), then the state line
/// ([`LiveCard::state_line`]), the protocol and the server, each truncated to the pane with
/// the full text on hover; on the right `Edit` (moves focus to the `Name` field) and the
/// Connect/Disconnect button ([`LiveCard::connect_button`]), whose click is returned.
fn header(
    ui: &mut Ui,
    h: &HeaderView,
    selected: Option<ProfileId>,
    live: &LiveCard,
) -> Option<MenuId> {
    let p = theme::current(ui);
    let button = live.connect_button(selected);
    let mut clicked = None;
    ui.horizontal(|ui| {
        let buttons_w = if button.is_some() { 230.0 } else { 90.0 };
        let text_w = (ui.available_width() - buttons_w).max(80.0);
        ui.allocate_ui_with_layout(
            egui::vec2(text_w, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_max_width(text_w);
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add(
                    egui::Label::new(
                        theme::sized(&h.name, TextSize::Display).color(theme::color(p.text)),
                    )
                    .truncate(),
                )
                .on_hover_text(&h.name);
                ui.add(
                    egui::Label::new(
                        theme::sized(live.state_line(selected), TextSize::Small)
                            .color(theme::color(p.secondary_text)),
                    )
                    .truncate(),
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(protocol_label(h.protocol))
                            .small()
                            .color(theme::color(p.secondary_text)),
                    );
                    ui.add(
                        egui::Label::new(
                            theme::mono(&h.server).color(theme::color(p.secondary_text)),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&h.server);
                });
            },
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if let Some(b) = button {
                let look = if b.label == text::DISCONNECT {
                    theme::danger_button(ui, b.label)
                } else {
                    theme::primary_button(ui, b.label)
                };
                if ui.add_enabled(b.enabled, look).clicked() {
                    clicked = Some(b.target);
                }
            }
            if ui.add(theme::secondary_button(ui, text::EDIT)).clicked() {
                ui.data_mut(|d| d.insert_temp(edit_key(), true));
            }
        });
    });
    ui.add_space(16.0);
    clicked
}

/// The egui id of the editor's `Name` field.
fn name_id() -> Id {
    Id::unique(("settings_field", "Name"))
}

/// The egui temp-memory key set by `Edit`: the `Name` field takes the focus and scrolls into
/// view once.
fn edit_key() -> Id {
    Id::unique("ocui_edit_scroll")
}

/// The two summary cards (task 045): Uptime (the selected Profile's while connected, else
/// [`text::NO_UPTIME`]) and Reconnect policy ([`text::AUTOMATIC`] and the Profile's
/// openconnect timeout).
fn summary_cards(ui: &mut Ui, view: &SettingsView, selected: Option<ProfileId>, live: &LiveCard) {
    let p = theme::current(ui);
    let uptime = live.uptime(selected).unwrap_or(text::NO_UPTIME).to_owned();
    ui.columns(2, |cols| {
        let card = |ui: &mut Ui, label: &str, value: RichText, extra: Option<String>| {
            theme::card(
                ui,
                p.group_bg,
                p.separator,
                egui::Margin::symmetric(16, 14),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(
                        RichText::new(label)
                            .small()
                            .color(theme::color(p.secondary_text)),
                    );
                    ui.add(egui::Label::new(value).truncate());
                    if let Some(e) = extra {
                        ui.label(
                            RichText::new(e)
                                .small()
                                .color(theme::color(p.secondary_text)),
                        );
                    }
                },
            );
        };
        card(
            &mut cols[0],
            text::UPTIME,
            theme::sized(uptime, TextSize::MonoValue).color(theme::color(p.text)),
            None,
        );
        card(
            &mut cols[1],
            text::RECONNECT_POLICY,
            theme::sized(text::AUTOMATIC, TextSize::Value).color(theme::color(p.text)),
            Some(text::timeout_line(view.reconnect_timeout)),
        );
    });
    ui.add_space(16.0);
}

#[allow(
    clippy::too_many_lines,
    reason = "one editor, drawn top to bottom in tab order"
)]
fn editor(
    ui: &mut Ui,
    view: &SettingsView,
    form: FormEdit<'_>,
    live: &LiveCard,
    menu: &mut Option<MenuId>,
    out: &mut Vec<SettingsMsg>,
) {
    if view.selected.is_none() {
        ui.label("Select a Profile, or add one with +.");
        return;
    }
    let FormEdit {
        name,
        server,
        username,
        auth_group,
        reconnect_timeout,
        password,
        totp,
        protocol,
        auth,
        fingerprint,
        remember,
        import: _,
        routing_mode,
        include,
        extra,
        dns_mode,
        dns_servers,
        search_domains,
    } = form;
    let selected = match view.selected {
        Some(ocui_core::settings_model::Selected::Existing(id)) => Some(id),
        _ => None,
    };
    if let Some(h) = &view.header {
        *menu = header(ui, h, selected, live);
    }
    summary_cards(ui, view, selected, live);
    let mut submit = false;
    theme::group(ui, |ui| {
        submit |= text_row(ui, view, "Name", FormField::Name, name);
        submit |= text_row(ui, view, "Server", FormField::Server, server);
        ui.horizontal(|ui| {
            let l = ui.label("Protocol");
            let mut chosen = protocol;
            let r = ui
                .add_enabled_ui(view.fields, |ui| {
                    egui::ComboBox::from_id_salt("settings_protocol")
                        .selected_text(protocol_label(chosen))
                        .show_ui(ui, |ui| {
                            for p in Protocol::ALL {
                                ui.selectable_value(&mut chosen, p, protocol_label(p));
                            }
                        })
                        .response
                })
                .inner
                .labelled_by(l.id);
            let _ = r;
            if chosen != protocol {
                out.push(SettingsMsg::SetProtocol(chosen));
            }
        });
        auth_row(ui, view, auth, out);
        submit |= text_row(ui, view, "Username", FormField::Username, username);
        submit |= text_row(ui, view, "Auth group", FormField::AuthGroup, auth_group);
        submit |= text_row(
            ui,
            view,
            "Reconnect timeout (seconds)",
            FormField::ReconnectTimeout,
            reconnect_timeout,
        );
        ui.horizontal(|ui| {
            let l = ui.label("Server fingerprint");
            let shown = fingerprint.unwrap_or("None");
            ui.label(shown).labelled_by(l.id);
            if ui
                .add_enabled(view.clear_fingerprint, Button::new("Clear"))
                .clicked()
            {
                out.push(SettingsMsg::ClearFingerprint);
            }
        });
    });
    if view.password_rows {
        ui.add_space(METRICS.row_spacing);
        theme::group(ui, |ui| {
            password_rows(ui, view, remember, password, totp, &mut submit, out);
        });
    }
    ui.add_space(METRICS.row_spacing * 2.0);
    theme::section_label(ui, text::ROUTING_CAPTION);
    submit |= theme::group(ui, |ui| {
        routing_section(ui, view, routing_mode, include, extra, out)
    });
    ui.add_space(METRICS.row_spacing * 2.0);
    theme::section_label(ui, text::DNS_CAPTION);
    submit |= theme::group(ui, |ui| {
        dns_section(ui, view, dns_mode, dns_servers, search_domains, out)
    });
    ui.add_space(METRICS.row_spacing * 2.0);
    theme::section_label(ui, text::KILL_SWITCH_CAPTION);
    theme::group(ui, |ui| kill_switch_section(ui, view, out));
    ui.add_space(METRICS.row_spacing);
    ui.horizontal(|ui| {
        if ui
            .add_enabled(view.save, theme::primary_button(ui, "Save"))
            .clicked()
        {
            out.push(SettingsMsg::Save);
        }
        if ui
            .add_enabled(view.revert, theme::secondary_button(ui, "Revert"))
            .clicked()
        {
            out.push(SettingsMsg::Revert);
        }
        if ui
            .add_enabled(
                view.make_default,
                theme::secondary_button(ui, text::MAKE_DEFAULT),
            )
            .clicked()
        {
            out.push(SettingsMsg::MakeDefault);
        }
    });
    if let Some(note) = view.note {
        ui.label(RichText::new(note).color(theme::color(theme::current(ui).secondary_text)));
    }
    if submit && view.prompt.is_none() {
        out.push(SettingsMsg::Save);
    }
}

/// The Routing labels of each mode (task 025).
pub const ROUTING_CHOICES: [(RoutingMode, &str); 2] = [
    (RoutingMode::Server, "Use the server's routes"),
    (RoutingMode::Only, "Only these networks"),
];

/// The title of each route list (task 025).
#[must_use]
pub const fn route_list_title(list: RouteList) -> &'static str {
    match list {
        RouteList::Include => "Only these networks",
        RouteList::Extra => "Also route these networks",
    }
}

/// The Routing section (task 025; module docs); `true` when Return left a row (submit).
fn routing_section(
    ui: &mut Ui,
    view: &SettingsView,
    mode: RoutingMode,
    include: Vec<Text<'_>>,
    extra: Vec<Text<'_>>,
    out: &mut Vec<SettingsMsg>,
) -> bool {
    ui.label(RichText::new("Routing").strong());
    ui.horizontal_wrapped(|ui| {
        for (choice, label) in ROUTING_CHOICES {
            let r = ui.add_enabled(view.fields, egui::RadioButton::new(mode == choice, label));
            // The accessible label names the group: `Routing: <choice>`.
            r.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::RadioButton,
                    view.fields,
                    mode == choice,
                    format!("Routing: {label}"),
                )
            });
            if r.clicked() && mode != choice {
                out.push(SettingsMsg::SetRoutingMode(choice));
            }
        }
    });
    let mut submit = false;
    if mode == RoutingMode::Only {
        submit |= route_list(ui, view, RouteList::Include, include, out);
    }
    submit |= route_list(ui, view, RouteList::Extra, extra, out);
    submit
}

/// One route list: its rows, its list-level error and `Add network`.
fn route_list(
    ui: &mut Ui,
    view: &SettingsView,
    list: RouteList,
    rows: Vec<Text<'_>>,
    out: &mut Vec<SettingsMsg>,
) -> bool {
    let title = route_list_title(list);
    let (whole, row_field, add): (FormField, fn(usize) -> FormField, bool) = match list {
        RouteList::Include => (FormField::IncludeList, FormField::Include, view.add_include),
        RouteList::Extra => (FormField::ExtraList, FormField::Extra, view.add_extra),
    };
    ui.label(title);
    let mut submit = false;
    for (i, row) in rows.into_iter().enumerate() {
        let n = i + 1;
        let error = view.error(row_field(i));
        let r = ui
            .horizontal(|ui| {
                let field = text_field(ui, Id::unique(("settings_route", title, i)), row);
                let label = format!("{title}, network {n}");
                ui.ctx().accesskit_node_builder(field.id, |b| {
                    b.set_label(label);
                    if let Some(e) = error {
                        b.set_description(e);
                    }
                });
                let remove = ui.add_enabled(view.fields, Button::new("Remove"));
                let remove_label = format!("Remove network {n} from {title}");
                ui.ctx()
                    .accesskit_node_builder(remove.id, |b| b.set_label(remove_label));
                if remove.clicked() {
                    out.push(SettingsMsg::RemoveNetwork(list, i));
                }
                field
            })
            .inner;
        error_line(ui, view, row_field(i));
        submit |= submitted(ui, &r);
    }
    error_line(ui, view, whole);
    let add_button = ui.add_enabled(add, Button::new("Add network"));
    let add_label = format!("Add network to {title}");
    ui.ctx()
        .accesskit_node_builder(add_button.id, |b| b.set_label(add_label));
    if add_button.clicked() {
        out.push(SettingsMsg::AddNetwork(list));
    }
    submit
}

/// The note under `Kill switch` (task 032).
pub const KILL_SWITCH_NOTE: &str =
    "Blocks traffic outside the VPN from Connect until you disconnect.";
/// The note under `Allow local network` (task 032).
pub const ALLOW_LAN_NOTE: &str = "Lets this Mac reach devices on the local network while blocked.";

/// The kill-switch section (task 032; module docs).
fn kill_switch_section(ui: &mut Ui, view: &SettingsView, out: &mut Vec<SettingsMsg>) {
    let mut on = view.kill_switch;
    if ui
        .add_enabled(
            view.kill_switch_enabled,
            Toggle::new(&mut on, "Kill switch"),
        )
        .changed()
    {
        out.push(SettingsMsg::SetKillSwitch(on));
    }
    ui.label(RichText::new(KILL_SWITCH_NOTE).weak());
    let mut lan = view.allow_lan;
    if ui
        .add_enabled(
            view.allow_lan_enabled,
            Toggle::new(&mut lan, "Allow local network"),
        )
        .changed()
    {
        out.push(SettingsMsg::SetAllowLan(lan));
    }
    ui.label(RichText::new(ALLOW_LAN_NOTE).weak());
}

/// The DNS labels of each mode (task 026).
pub const DNS_CHOICES: [(DnsMode, &str); 2] = [
    (DnsMode::Server, "Use the server's DNS"),
    (DnsMode::Custom, "Use these DNS servers"),
];

/// The title, row noun and add-button text of each DNS list (task 026).
#[must_use]
pub const fn dns_list_text(list: DnsList) -> (&'static str, &'static str, &'static str) {
    match list {
        DnsList::Servers => ("DNS servers", "server", "Add server"),
        DnsList::SearchDomains => ("Search domains", "domain", "Add domain"),
    }
}

/// The DNS section (task 026; module docs); `true` when Return left a row (submit).
fn dns_section(
    ui: &mut Ui,
    view: &SettingsView,
    mode: DnsMode,
    servers: Vec<Text<'_>>,
    domains: Vec<Text<'_>>,
    out: &mut Vec<SettingsMsg>,
) -> bool {
    ui.label(RichText::new("DNS").strong());
    ui.horizontal_wrapped(|ui| {
        for (choice, label) in DNS_CHOICES {
            let r = ui.add_enabled(view.fields, egui::RadioButton::new(mode == choice, label));
            // The accessible label names the group: `DNS: <choice>`.
            r.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::RadioButton,
                    view.fields,
                    mode == choice,
                    format!("DNS: {label}"),
                )
            });
            if r.clicked() && mode != choice {
                out.push(SettingsMsg::SetDnsMode(choice));
            }
        }
    });
    let mut submit = false;
    if mode == DnsMode::Custom {
        submit |= dns_list(ui, view, DnsList::Servers, servers, out);
        submit |= dns_list(ui, view, DnsList::SearchDomains, domains, out);
        ui.label(text::DNS_HELP);
    }
    submit
}

/// One DNS list: its rows, its list-level error and its add button.
fn dns_list(
    ui: &mut Ui,
    view: &SettingsView,
    list: DnsList,
    rows: Vec<Text<'_>>,
    out: &mut Vec<SettingsMsg>,
) -> bool {
    let (title, noun, add_text) = dns_list_text(list);
    let (whole, row_field, add): (FormField, fn(usize) -> FormField, bool) = match list {
        DnsList::Servers => (
            FormField::DnsServerList,
            FormField::DnsServer,
            view.add_dns_server,
        ),
        DnsList::SearchDomains => (
            FormField::SearchDomainList,
            FormField::SearchDomain,
            view.add_search_domain,
        ),
    };
    ui.label(title);
    let mut submit = false;
    for (i, row) in rows.into_iter().enumerate() {
        let n = i + 1;
        let error = view.error(row_field(i));
        let r = ui
            .horizontal(|ui| {
                let field = text_field(ui, Id::unique(("settings_dns", title, i)), row);
                let label = format!("{title}, {noun} {n}");
                ui.ctx().accesskit_node_builder(field.id, |b| {
                    b.set_label(label);
                    if let Some(e) = error {
                        b.set_description(e);
                    }
                });
                let remove = ui.add_enabled(view.fields, Button::new("Remove"));
                let remove_label = format!("Remove {noun} {n} from {title}");
                ui.ctx()
                    .accesskit_node_builder(remove.id, |b| b.set_label(remove_label));
                if remove.clicked() {
                    out.push(SettingsMsg::RemoveDnsEntry(list, i));
                }
                field
            })
            .inner;
        error_line(ui, view, row_field(i));
        submit |= submitted(ui, &r);
    }
    error_line(ui, view, whole);
    let add_button = ui.add_enabled(add, Button::new(add_text));
    let add_label = format!("{add_text} to {title}");
    ui.ctx()
        .accesskit_node_builder(add_button.id, |b| b.set_label(add_label));
    if add_button.clicked() {
        out.push(SettingsMsg::AddDnsEntry(list));
    }
    submit
}

/// The Authentication choice (task 020): a labelled group of two radio buttons; `Single sign-on
/// (browser)` is enabled only while the view says so, with the AnyConnect-only note otherwise.
fn auth_row(ui: &mut Ui, view: &SettingsView, auth: Auth, out: &mut Vec<SettingsMsg>) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Authentication");
        for (choice, text, enabled) in [
            (Auth::Password, "Password", view.fields),
            (Auth::Sso, "Single sign-on (browser)", view.auth.sso_enabled),
        ] {
            let r = ui.add_enabled(enabled, egui::RadioButton::new(auth == choice, text));
            // The accessible label names the group: `Authentication: <choice>`.
            r.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::RadioButton,
                    enabled,
                    auth == choice,
                    format!("Authentication: {text}"),
                )
            });
            if r.clicked() && auth != choice {
                out.push(SettingsMsg::SetAuth(choice));
            }
        }
    });
    if let Some(note) = view.auth.note {
        ui.label(note);
    }
}

/// `Remember password`, the password row, `Forget password`, the TOTP secret row and
/// `Remove TOTP` (all hidden for SSO, task 020; the rows per [`secret_row`], task 042).
#[allow(
    clippy::too_many_arguments,
    reason = "the editor's secret rows share its submit flag and message list"
)]
fn password_rows(
    ui: &mut Ui,
    view: &SettingsView,
    remember: bool,
    password: ocui_core::settings_model::Secret<'_>,
    totp: ocui_core::settings_model::Secret<'_>,
    submit: &mut bool,
    out: &mut Vec<SettingsMsg>,
) {
    let mut remember = remember;
    if ui
        .add_enabled(
            view.remember,
            Toggle::new(&mut remember, "Remember password"),
        )
        .changed()
    {
        out.push(SettingsMsg::SetRemember(remember));
    }
    secret_row(
        ui,
        SecretUi {
            row: view.password_row,
            label: "Password",
            id: password_id(),
            change: view.change_password,
            kind: SecretKind::Password,
        },
        password,
        submit,
        out,
    );
    error_line(ui, view, FormField::Password);
    if ui
        .add_enabled(view.forget, Button::new("Forget password"))
        .clicked()
    {
        out.push(SettingsMsg::ForgetClicked);
    }
    secret_row(
        ui,
        SecretUi {
            row: view.totp_row,
            label: "TOTP secret",
            id: totp_id(),
            change: view.change_totp,
            kind: SecretKind::Totp,
        },
        totp,
        submit,
        out,
    );
    error_line(ui, view, FormField::Totp);
    if ui
        .add_enabled(view.remove_totp, Button::new("Remove TOTP"))
        .clicked()
    {
        out.push(SettingsMsg::RemoveTotpClicked);
    }
}

/// One secret row's fixed parts (task 042).
#[derive(Clone, Copy)]
struct SecretUi {
    row: SecretRow,
    label: &'static str,
    id: Id,
    change: bool,
    kind: SecretKind,
}

/// A secret's row (task 042): `In Keychain` with `Change` while one is stored (no field,
/// nothing of the secret), else the masked field, with `Cancel` under it after `Change`.
fn secret_row(
    ui: &mut Ui,
    s: SecretUi,
    secret: Secret<'_>,
    submit: &mut bool,
    out: &mut Vec<SettingsMsg>,
) {
    let (change_label, cancel_label) = match s.kind {
        SecretKind::Password => (text::CHANGE_PASSWORD, text::CANCEL_PASSWORD),
        SecretKind::Totp => (text::CHANGE_TOTP, text::CANCEL_TOTP),
    };
    match s.row {
        SecretRow::InKeychain => {
            ui.horizontal(|ui| {
                let p = theme::current(ui);
                ui.add_sized(
                    egui::vec2(FIELD_LABEL_W, 28.0),
                    egui::Label::new(RichText::new(s.label).color(theme::color(p.secondary_text))),
                );
                ui.label(theme::icon(Icon::Keychain).color(theme::color(p.ok_text)));
                ui.label(RichText::new(text::IN_KEYCHAIN).color(theme::color(p.ok_text)));
                let change = ui.add_enabled(s.change, Button::new(text::CHANGE));
                ui.ctx()
                    .accesskit_node_builder(change.id, |b| b.set_label(change_label));
                if change.clicked() {
                    out.push(SettingsMsg::ChangeSecret(s.kind));
                }
            });
        }
        SecretRow::Field { cancel } => {
            let field = ui
                .horizontal(|ui| {
                    let l = ui.label(s.label);
                    password_field(ui, s.id, "", secret).labelled_by(l.id)
                })
                .inner;
            *submit |= submitted(ui, &field);
            if cancel {
                let b = ui.button(text::CANCEL);
                ui.ctx()
                    .accesskit_node_builder(b.id, |n| n.set_label(cancel_label));
                if b.clicked() {
                    out.push(SettingsMsg::CancelChange(s.kind));
                }
            }
        }
    }
    clear_undo(ui, s.id);
}

fn prompt(ui: &mut Ui, view: &SettingsView, out: &mut Vec<SettingsMsg>) {
    let Some(p) = &view.prompt else {
        return;
    };
    let modal = Modal::new(Id::unique("settings_prompt")).show(ui.ctx(), |ui| {
        ui.label(&p.text);
        ui.horizontal(|ui| {
            for (choice, label) in &p.buttons {
                let r = ui.button(*label);
                if *choice == p.default && !ui.ctx().memory(|m| m.focused().is_some()) {
                    r.request_focus();
                }
                if r.clicked() {
                    out.push(SettingsMsg::Answer(*choice));
                }
            }
        });
    });
    let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
    if escape || (modal.should_close() && !enter) {
        out.push(SettingsMsg::Answer(PromptChoice::Cancel));
    } else if enter && out.is_empty() {
        out.push(SettingsMsg::Answer(p.default));
    }
}

/// The paste box over `paste` (multi-line, not masked), by the same rule as [`text_field`].
fn paste_box(ui: &mut Ui, paste: Secret<'_>) -> Response {
    match paste {
        Secret::Edit(buffer) => ui.add(
            TextEdit::multiline(&mut SecretText(buffer))
                .id(paste_id())
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        ),
        Secret::Show(buffer) => {
            let mut shown = buffer.as_str();
            ui.add_enabled(
                false,
                TextEdit::multiline(&mut shown)
                    .id(paste_id())
                    .desired_rows(3)
                    .interactive(false),
            )
        }
    }
}

fn headers(ui: &mut Ui, names: &[&str]) {
    for h in names {
        ui.strong(*h);
    }
    ui.end_row();
}

fn preview(ui: &mut Ui, sheet: &ImportView, out: &mut Vec<SettingsMsg>) {
    egui::Grid::new("settings_import_preview")
        .striped(true)
        .num_columns(PREVIEW_HEADERS.len())
        .show(ui, |ui| {
            headers(ui, &PREVIEW_HEADERS);
            for row in &sheet.rows {
                let mut checked = row.checked;
                let r = ui.add_enabled(row.enabled, egui::Checkbox::without_text(&mut checked));
                let label = row.name.clone();
                ui.ctx()
                    .accesskit_node_builder(r.id, |b| b.set_label(label));
                if r.changed() {
                    out.push(SettingsMsg::Import(ImportMsg::Toggle(row.index, checked)));
                }
                ui.label(&row.name);
                ui.label(&row.server);
                ui.label(&row.protocol);
                ui.label(&row.username);
                ui.label(&row.auth_group);
                ui.end_row();
            }
        });
}

fn not_imported(ui: &mut Ui, sheet: &ImportView) {
    egui::Grid::new("settings_import_not_imported")
        .striped(true)
        .num_columns(NOT_IMPORTED_HEADERS.len())
        .show(ui, |ui| {
            headers(ui, &NOT_IMPORTED_HEADERS);
            for row in &sheet.not_imported {
                ui.label(&row.item);
                ui.label(&row.reason);
                ui.end_row();
            }
        });
}

fn import_sheet(ui: &mut Ui, sheet: &ImportView, edit: ImportEdit<'_>, out: &mut Vec<SettingsMsg>) {
    let ImportEdit { paste, username } = edit;
    let send = |out: &mut Vec<SettingsMsg>, m| out.push(SettingsMsg::Import(m));
    let modal = Modal::new(Id::unique("settings_import")).show(ui.ctx(), |ui| {
        ui.set_width(600.0);
        ui.heading("Import Profiles");
        ui.horizontal(|ui| {
            if ui
                .add_enabled(sheet.controls, Button::new("Choose AnyConnect file…"))
                .clicked()
            {
                send(out, ImportMsg::ChooseFile);
            }
            if ui
                .add_enabled(sheet.controls, Button::new("Find AnyConnect profiles"))
                .clicked()
            {
                send(out, ImportMsg::Find);
            }
        });
        let l = ui.label("openconnect command line");
        paste_box(ui, paste).labelled_by(l.id);
        if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), paste_id()) {
            state.clear_undoer();
            state.store(ui.ctx(), paste_id());
        }
        if ui
            .add_enabled(sheet.controls, Button::new("Read"))
            .clicked()
        {
            send(out, ImportMsg::Read);
        }
        if let Some(status) = &sheet.status {
            ui.label(status);
        }
        ui.separator();
        ui.horizontal(|ui| {
            let l = ui.label("Username for Profiles without one");
            text_field(ui, Id::unique("settings_import_username"), username).labelled_by(l.id);
        });
        if let Some(e) = sheet.username_error {
            ui.label(RichText::new(e).color(ui.visuals().error_fg_color));
        }
        if let Some(t) = &sheet.username_needed {
            ui.label(t);
        }
        ScrollArea::vertical()
            .id_salt("settings_import_scroll")
            .max_height(240.0)
            .show(ui, |ui| {
                preview(ui, sheet, out);
                ui.separator();
                ui.strong("Not imported");
                not_imported(ui, sheet);
            });
        if let Some(note) = &sheet.note {
            ui.label(note);
        }
        if let Some(e) = &sheet.error {
            ui.label(RichText::new(e).color(ui.visuals().error_fg_color));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(sheet.import, Button::new("Import"))
                .clicked()
            {
                send(out, ImportMsg::Import);
            }
            if ui
                .add_enabled(sheet.cancel, Button::new("Cancel"))
                .clicked()
            {
                send(out, ImportMsg::Cancel);
            }
        });
    });
    let escape = ui.input(|i| i.key_pressed(Key::Escape));
    if sheet.cancel && (escape || modal.should_close()) && out.is_empty() {
        send(out, ImportMsg::Cancel);
    }
}

/// Draws the window into `ui` with no live connection data ([`LiveCard::empty`]) and returns
/// the messages of this frame, in the order the user's input made them (no `Uninstall
/// OpenConnect UI…` button: [`draw_window`] with `None`).
pub fn draw(ui: &mut Ui, view: &SettingsView, form: FormEdit<'_>) -> Vec<SettingsMsg> {
    draw_window(ui, view, form, None, &LiveCard::empty()).msgs
}

/// The General section's `Uninstall OpenConnect UI…` button (task 029.01; task 045: a danger
/// outline button), enabled when `enabled` (no Helper op runs); `true` when it was clicked.
pub fn uninstall_group(ui: &mut Ui, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        theme::danger_outline_button(ui, ocui_core::uninstall::text::ACTION),
    )
    .clicked()
}

/// What one frame of the window made (task 045).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsFrame {
    /// The messages, in the order the user's input made them.
    pub msgs: Vec<SettingsMsg>,
    /// `Uninstall OpenConnect UI…` was clicked.
    pub uninstall: bool,
    /// The menu item the detail pane's Connect/Disconnect button clicked.
    pub menu: Option<MenuId>,
}

/// [`draw`] with the live connection data `live` (the sidebar card, the detail pane's state
/// line, uptime and Connect/Disconnect button), plus the General section's `Uninstall
/// OpenConnect UI…` button when `uninstall` is `Some(enabled)` (the Helper install is set up;
/// task 029.01).
pub fn draw_window(
    ui: &mut Ui,
    view: &SettingsView,
    form: FormEdit<'_>,
    uninstall: Option<bool>,
    live: &LiveCard,
) -> SettingsFrame {
    let mut form = form;
    let mut frame = SettingsFrame::default();
    let sheet_edit = form.import.take();
    let mut out = Vec::new();
    let tab = view.history.tab;
    let sidebar_fill = theme::color(theme::current(ui).sidebar_bg);
    let edge = theme::color(theme::current(ui).row_separator);
    Panel::left("settings_sidebar")
        .resizable(false)
        .exact_size(METRICS.sidebar_width)
        .frame(
            egui::Frame::new()
                .fill(sidebar_fill)
                .stroke(egui::Stroke::new(1.0, edge))
                .inner_margin(egui::Margin::symmetric(12, 0)),
        )
        .show(ui, |ui| sidebar(ui, view, live, &mut out));
    match tab {
        SettingsTab::Profiles => profiles(ui, view, form, live, &mut frame.menu, &mut out),
        SettingsTab::Trusted => {
            section(ui, |ui| trusted(ui, &view.trusted, &mut out));
        }
        SettingsTab::History => {
            egui::CentralPanel::default()
                .frame(pane_frame(ui))
                .show(ui, |ui| history(ui, &view.history, &mut out));
        }
        SettingsTab::General => section(ui, |ui| {
            section_title(ui, text::GENERAL);
            theme::section_label(ui, text::STARTUP);
            theme::group(ui, |ui| general(ui, view, &mut out));
            ui.add_space(METRICS.row_spacing * 2.0);
            theme::section_label(ui, text::SHORTCUT_AND_TOOLS);
            theme::group(ui, |ui| {
                recorder(ui, &view.hotkey, &mut out);
                theme::row_separator(ui);
                cli_tool(ui, view.cli_command.as_deref());
            });
            ui.add_space(METRICS.row_spacing * 3.0);
            ui.horizontal(|ui| {
                let p = theme::current(ui);
                ui.label(
                    RichText::new(text::DOCK_NOTE)
                        .small()
                        .color(theme::color(p.secondary_text)),
                );
                if let Some(enabled) = uninstall {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        frame.uninstall = uninstall_group(ui, enabled);
                    });
                }
            });
        }),
    }
    // The modals are drawn in every section (task 042).
    prompt(ui, view, &mut out);
    clear_confirm(ui, &view.history, &mut out);
    if let (Some(sheet), Some(edit)) = (&view.sheet, sheet_edit) {
        import_sheet(ui, sheet, edit, &mut out);
    }
    frame.msgs = out;
    frame
}

/// A section pane's frame: the window colour and the canvas's padding.
fn pane_frame(ui: &Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(theme::color(theme::current(ui).window_bg))
        .inner_margin(egui::Margin::symmetric(28, 24))
}

/// A section's pane: the central panel with a vertical scroll area.
fn section(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::CentralPanel::default()
        .frame(pane_frame(ui))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, add);
        });
}

/// The Profiles section: the banner, the list (or the empty state) and the detail pane.
fn profiles(
    ui: &mut Ui,
    view: &SettingsView,
    form: FormEdit<'_>,
    live: &LiveCard,
    menu: &mut Option<MenuId>,
    out: &mut Vec<SettingsMsg>,
) {
    if let Some(banner) = &view.banner {
        Panel::top("settings_banner").show(ui, |ui| {
            ui.label(RichText::new(banner).color(ui.visuals().warn_fg_color));
        });
    }
    if view.empty {
        egui::CentralPanel::default()
            .frame(pane_frame(ui))
            .show(ui, |ui| empty_state(ui, view, out));
        return;
    }
    let edge = theme::color(theme::current(ui).row_separator);
    let fill = theme::color(theme::current(ui).window_bg);
    Panel::left("settings_list")
        .resizable(false)
        .exact_size(LIST_WIDTH)
        .frame(
            egui::Frame::new()
                .fill(fill)
                .stroke(egui::Stroke::new(1.0, edge))
                .inner_margin(egui::Margin::symmetric(12, 0)),
        )
        .show(ui, |ui| list_pane(ui, view, live, out));
    egui::CentralPanel::default()
        .frame(pane_frame(ui))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| editor(ui, view, form, live, menu, out));
        });
}

/// The Helper row (task 029, module docs); returns the op of a clicked button.
pub fn helper_row(
    ui: &mut Ui,
    row: &ocui_core::helper_setup::HelperRowView,
) -> Option<ocui_core::helper_setup::HelperOp> {
    let mut clicked = None;
    Panel::top("settings_helper").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(format!("Helper: {}", row.status));
            if let Some((op, label)) = row.install
                && ui.add_enabled(row.enabled, Button::new(label)).clicked()
            {
                clicked = Some(op);
            }
            if row.remove
                && ui
                    .add_enabled(row.enabled, Button::new("Remove…"))
                    .clicked()
            {
                clicked = Some(ocui_core::helper_setup::HelperOp::Remove);
            }
        });
        if let Some(note) = &row.note {
            ui.label(RichText::new(note).color(ui.visuals().warn_fg_color));
        }
    });
    clicked
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use ocui_core::login_item::{
        LoginItemError, LoginItemJob, LoginItemRequest, LoginItemResult, LoginItemStatus,
        UnknownStatus,
    };
    use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput};
    use ocui_core::settings_model::{
        JobResult, Outcome, PasswordStatus, ReadOnlyCause, SettingsEffect, SettingsState,
        TotpStatus,
    };

    use super::*;

    const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
    const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
    const PW: &str = "PLANTED-pw-011";

    fn id(s: &str) -> ProfileId {
        ProfileId::parse(s).unwrap()
    }

    fn profile(i: &str, name: &str) -> Profile {
        let fields = ProfileFields::parse(&ProfileInput {
            name: name.into(),
            server_url: "vpn.example.com".into(),
            username: "alice".into(),
            ..ProfileInput::default()
        })
        .unwrap();
        Profile::new(id(i), fields)
    }

    fn worker(list: &[Profile], outcome: Outcome) -> SettingsMsg {
        SettingsMsg::Worker(JobResult {
            list: list.to_vec(),
            read_only: None,
            outcome,
        })
    }

    /// The window over a loaded state with `list[0]`... selected by name order and `status`.
    struct Ui1 {
        state: SettingsState,
        sent: Vec<SettingsMsg>,
        login_read: LoginItemRequest,
        /// Task 045: the live card the window draws.
        live: LiveCard,
        /// Task 045: the Connect/Disconnect clicks.
        menu: Vec<MenuId>,
    }

    fn opened(list: &[Profile], select: &str, status: PasswordStatus) -> Ui1 {
        opened_totp(list, select, status, TotpStatus::NotStored)
    }

    fn opened_totp(
        list: &[Profile],
        select: &str,
        status: PasswordStatus,
        totp: TotpStatus,
    ) -> Ui1 {
        let (mut state, fx) = SettingsState::new(list.to_vec(), None);
        let login_read = fx
            .into_iter()
            .find_map(|e| match e {
                SettingsEffect::LoginItem(r) => Some(r),
                _ => None,
            })
            .unwrap();
        let _ = state.update(worker(list, Outcome::Loaded));
        let first = state.view().selected;
        if first != Some(ocui_core::settings_model::Selected::Existing(id(select))) {
            let Some(ocui_core::settings_model::Selected::Existing(f)) = first else {
                panic!()
            };
            let _ = state.update(worker(
                list,
                Outcome::Status {
                    id: f,
                    status: PasswordStatus::NotStored,
                    totp: TotpStatus::NotStored,
                },
            ));
            let _ = state.update(SettingsMsg::Select(id(select)));
        }
        let _ = state.update(worker(
            list,
            Outcome::Status {
                id: id(select),
                status,
                totp,
            },
        ));
        Ui1 {
            state,
            sent: Vec::new(),
            login_read,
            live: LiveCard::empty(),
            menu: Vec::new(),
        }
    }

    /// The Name buffer, as the window edits it (the state must allow edits).
    fn edit_name(state: &mut SettingsState) -> &mut String {
        match state.edit().name {
            Text::Edit(name) => name,
            Text::Show(_) => panic!("Name is not editable"),
        }
    }

    fn harness(ui1: Ui1) -> Harness<'static, Ui1> {
        harness_sized(ui1, egui::vec2(SIZE[0], SIZE[1]))
    }

    fn harness_sized(ui1: Ui1, size: egui::Vec2) -> Harness<'static, Ui1> {
        // Task 042: the theme, as `tray` installs it on the window's context.
        let mut h = Harness::builder()
            .with_size(size)
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, s: &mut Ui1| {
                    let view = s.state.view();
                    let live = s.live.clone();
                    let frame = draw_window(ui, &view, s.state.edit(), None, &live);
                    s.menu.extend(frame.menu);
                    for m in frame.msgs {
                        s.sent.push(m.clone());
                        let fx = s.state.update(m);
                        assert!(fx.iter().all(|e| matches!(
                            e,
                            SettingsEffect::Run(_)
                                | SettingsEffect::CloseWindow
                                | SettingsEffect::FocusWindow
                                | SettingsEffect::ChooseFile
                                | SettingsEffect::LoginItem(_)
                                | SettingsEffect::History(_)
                                | SettingsEffect::App(_)
                                | SettingsEffect::RequestLocation
                                | SettingsEffect::ReadCurrentSsid
                                | SettingsEffect::OpenPrivacySettings
                                | SettingsEffect::TryHotkey(_)
                        )));
                    }
                },
                ui1,
            );
        h.run();
        h
    }

    const ROLES: [Role; 6] = [
        Role::Button,
        Role::TextInput,
        Role::PasswordInput,
        Role::CheckBox,
        Role::Switch,
        Role::ComboBox,
    ];

    /// T47: every control has an AccessKit label, and each named control is there.
    #[test]
    fn every_control_labelled() {
        let mut ui1 = opened_totp(
            &[profile(P1, "Work"), profile(P2, "Home")],
            P1,
            PasswordStatus::Stored,
            TotpStatus::Stored,
        );
        let _ = ui1.state.update(SettingsMsg::SetRemember(true));
        // Task 042: the stored secrets' fields are drawn after `Change`.
        let _ = ui1
            .state
            .update(SettingsMsg::ChangeSecret(SecretKind::Password));
        let _ = ui1
            .state
            .update(SettingsMsg::ChangeSecret(SecretKind::Totp));
        let h = harness(ui1);
        let mut seen = 0;
        for node in h.root().children_recursive() {
            let n = node.accesskit_node();
            if ROLES.contains(&n.role()) {
                seen += 1;
                let label = n.label().unwrap_or_default();
                assert!(!label.trim().is_empty(), "{:?} without a label", n.role());
            }
        }
        assert!(seen >= 18, "{seen}");
        for label in [
            "Add Profile",
            "Duplicate",
            "Delete",
            "Name",
            "Server",
            "Protocol",
            "Username",
            "Auth group",
            "Reconnect timeout (seconds)",
            "Clear",
            "Remember password",
            "Password",
            "Forget password",
            "TOTP secret",
            "Remove TOTP",
            "Save",
            "Revert",
        ] {
            assert!(h.query_by_label(label).is_some(), "{label}");
        }
        // Task 042: `Open at login` is in the General section.
        let mut general = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
        let _ = general.state.update(SettingsMsg::Tab(SettingsTab::General));
        assert!(harness(general).query_by_label("Open at login").is_some());
        // Task 019: the TOTP field is a password input (masked).
        assert_eq!(
            h.get_by_label("TOTP secret").accesskit_node().role(),
            Role::PasswordInput
        );
        assert!(h.query_by_label_contains("Server fingerprint").is_some());
    }

    /// T41 (task 020, accessibility): the Authentication choice is two labelled radio buttons;
    /// `Single sign-on (browser)` is disabled with the note for `gp`; choosing it sends `SetAuth`
    /// and hides the password rows and 019's TOTP rows (T45, D14).
    #[test]
    fn authentication_choice_is_labelled() {
        use ocui_core::profile::Protocol;
        let list = [profile(P1, "Work")];
        let mut ui1 = opened_totp(&list, P1, PasswordStatus::Stored, TotpStatus::Stored);
        // Task 042: the `TOTP secret` field is drawn after `Change`.
        let _ = ui1
            .state
            .update(SettingsMsg::ChangeSecret(SecretKind::Totp));
        let mut h = harness(ui1);
        let pw = h.get_by_label("Authentication: Password");
        assert_eq!(pw.accesskit_node().role(), Role::RadioButton);
        let sso = h.get_by_label("Authentication: Single sign-on (browser)");
        assert!(!sso.accesskit_node().is_disabled());
        assert!(h.query_by_label("Remember password").is_some());
        assert!(h.query_by_label("TOTP secret").is_some());
        assert!(h.query_by_label("Remove TOTP").is_some());
        sso.click();
        h.run();
        h.run();
        assert!(h.state().sent.contains(&SettingsMsg::SetAuth(Auth::Sso)));
        assert_eq!(h.state().state.form().fields.auth, Auth::Sso);
        assert!(h.query_by_label("Remember password").is_none());
        assert!(h.query_by_label("Forget password").is_none());
        assert!(h.query_by_label("TOTP secret").is_none());
        assert!(h.query_by_label("Remove TOTP").is_none());
        assert!(
            h.root()
                .children_recursive()
                .all(|n| n.accesskit_node().role() != Role::PasswordInput)
        );
        let mut ui1 = opened(&[profile(P1, "Work")], P1, PasswordStatus::Stored);
        let _ = ui1.state.update(SettingsMsg::SetProtocol(Protocol::Gp));
        let h = harness(ui1);
        assert!(
            h.get_by_label("Authentication: Single sign-on (browser)")
                .accesskit_node()
                .is_disabled()
        );
        assert!(
            h.query_by_label_contains("Single sign-on is supported for AnyConnect only")
                .is_some()
        );
    }

    fn focused_label(h: &Harness<'_, Ui1>) -> String {
        h.root()
            .children_recursive()
            .find(|n| n.accesskit_node().is_focused())
            .and_then(|n| n.accesskit_node().label())
            .unwrap_or_default()
    }

    /// The Work Profile with a pin, Stored password and TOTP, a dirty name (Save and Revert
    /// enabled), after `changes`; then the labels Tab focuses `n` times from `Name`.
    fn order_from_name(changes: &[SettingsMsg], n: usize) -> Vec<String> {
        let list = [ProfileFields::parse(&ProfileInput {
            name: "Work".into(),
            server_url: "vpn.example.com".into(),
            username: "alice".into(),
            server_fingerprint: Some(
                "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=".into(),
            ),
            ..ProfileInput::default()
        })
        .map(|f| Profile::new(id(P1), f))
        .unwrap()];
        // Task 019: a stored TOTP, so `Remove TOTP` is enabled and in the order.
        let mut ui1 = opened_totp(&list, P1, PasswordStatus::Stored, TotpStatus::Stored);
        for m in changes {
            let _ = ui1.state.update(m.clone());
        }
        edit_name(&mut ui1.state).push('x'); // dirty: Save and Revert enabled
        let mut h = harness(ui1);
        h.get_by_label("Name").focus();
        h.run();
        assert_eq!(focused_label(&h), "Name");
        let mut order = Vec::new();
        for _ in 0..n {
            h.key_press(Key::Tab);
            h.run();
            order.push(focused_label(&h));
        }
        order
    }

    /// T48: Tab from Name visits the editor's controls in visual order (task 042: after
    /// `Change` on both stored secrets, each field is followed by its `Cancel`).
    #[test]
    fn tab_order() {
        // Task 026: the two DNS radio buttons follow Routing; task 032: `Kill switch` follows
        // DNS (`Allow local network` is disabled while it is off, so not in the order).
        let order = order_from_name(
            &[
                SettingsMsg::ChangeSecret(SecretKind::Password),
                SettingsMsg::ChangeSecret(SecretKind::Totp),
            ],
            23,
        );
        assert_eq!(
            order,
            [
                "Server",
                "Protocol",
                "Authentication: Password",
                "Authentication: Single sign-on (browser)",
                "Username",
                "Auth group",
                "Reconnect timeout (seconds)",
                "Clear",
                "Remember password",
                "Password",
                "Cancel password change",
                "Forget password",
                "TOTP secret",
                "Cancel TOTP secret change",
                "Remove TOTP",
                "Routing: Use the server's routes",
                "Routing: Only these networks",
                "Add network to Also route these networks",
                "DNS: Use the server's DNS",
                "DNS: Use these DNS servers",
                "Kill switch",
                "Save",
                "Revert"
            ]
        );
        // Task 045 (r2 F2c): the header's buttons come before `Name`: Shift+Tab from `Name`
        // reaches `Edit`, then Connect (right-to-left layout).
        let list = [profile(P1, "Work")];
        let mut ui1 = opened(&list, P1, PasswordStatus::NotStored);
        ui1.live = menu_of(&list, None);
        let mut h = harness(ui1);
        h.get_by_label("Name").focus();
        h.run();
        let mut back = Vec::new();
        for _ in 0..2 {
            h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Tab);
            h.run();
            back.push(focused_label(&h));
        }
        assert_eq!(back, [text::EDIT, text::CONNECT]);
    }

    /// Task 042 (AC 6): with both secrets `In Keychain`, Tab reaches each `Change` in place
    /// of its field.
    #[test]
    fn tab_order_in_keychain() {
        let order = order_from_name(&[], 21);
        assert_eq!(
            &order[8..13],
            [
                "Remember password",
                "Change password",
                "Forget password",
                "Change TOTP secret",
                "Remove TOTP",
            ]
        );
        assert_eq!(order.len(), 21);
        assert_eq!(order[20], "Revert");
    }

    /// T32 (task 025, §4c accessibility): the Routing section's controls are labelled; an
    /// invalid row's error is its description; the clicks send the three messages.
    #[test]
    fn routing_section_is_labelled() {
        let list = [profile(P1, "Work")];
        // Tall enough that the whole editor is on screen without scrolling (clicks land).
        let mut h = harness_sized(
            opened(&list, P1, PasswordStatus::NotStored),
            egui::vec2(SIZE[0], 1400.0),
        );
        let server = h.get_by_label("Routing: Use the server's routes");
        assert_eq!(server.accesskit_node().role(), Role::RadioButton);
        assert!(
            h.query_by_label("Add network to Only these networks")
                .is_none()
        );
        h.get_by_label("Routing: Only these networks").click();
        h.run();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::SetRoutingMode(RoutingMode::Only))
        );
        h.get_by_label("Add network to Only these networks").click();
        h.run();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::AddNetwork(RouteList::Include))
        );
        let row = h.get_by_label("Only these networks, network 1");
        assert_eq!(row.accesskit_node().role(), Role::TextInput);
        assert!(
            h.query_by_label("Remove network 1 from Only these networks")
                .is_some()
        );
        h.get_by_label("Add network to Also route these networks")
            .click();
        h.run();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::AddNetwork(RouteList::Extra))
        );
        // Save with empty rows: each row's error is its description.
        h.state_mut().state.update(SettingsMsg::Save);
        h.run();
        h.run();
        assert_eq!(
            h.get_by_label("Also route these networks, network 1")
                .accesskit_node()
                .description()
                .as_deref(),
            Some("Required")
        );
        h.get_by_label("Remove network 1 from Also route these networks")
            .click();
        h.run();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::RemoveNetwork(RouteList::Extra, 0))
        );
        assert!(
            h.query_by_label("Also route these networks, network 1")
                .is_none()
        );
    }

    /// T36 (task 032, §4c accessibility): the kill-switch checkboxes are labelled with their
    /// visible text; `Allow local network` is disabled until `Kill switch` is checked; the clicks
    /// send their messages.
    #[test]
    fn kill_switch_toggles_are_labelled() {
        let list = [profile(P1, "Work")];
        let mut h = harness_sized(
            opened(&list, P1, PasswordStatus::NotStored),
            egui::vec2(SIZE[0], 1600.0),
        );
        let ks = h.get_by_label("Kill switch");
        assert_eq!(ks.accesskit_node().role(), Role::Switch);
        assert!(!ks.accesskit_node().is_disabled());
        assert!(
            h.get_by_label("Allow local network")
                .accesskit_node()
                .is_disabled()
        );
        assert!(h.query_by_label(KILL_SWITCH_NOTE).is_some());
        assert!(h.query_by_label(ALLOW_LAN_NOTE).is_some());
        h.get_by_label("Kill switch").click();
        h.run();
        h.run();
        assert!(h.state().sent.contains(&SettingsMsg::SetKillSwitch(true)));
        assert!(
            !h.get_by_label("Allow local network")
                .accesskit_node()
                .is_disabled()
        );
        h.get_by_label("Allow local network").click();
        h.run();
        h.run();
        assert!(h.state().sent.contains(&SettingsMsg::SetAllowLan(true)));
        let f = &h.state().state.form().fields;
        assert!(f.kill_switch && f.allow_lan);
    }

    /// T27 (task 026, §4c accessibility, D16): the DNS section's controls are labelled; the
    /// lists and the help text are drawn only for `Use these DNS servers`; an invalid row's
    /// error is its description; the clicks send the three messages.
    #[test]
    fn dns_section_is_labelled() {
        use ocui_core::profile::DnsMode;
        use ocui_core::settings_model::DnsList;
        let list = [profile(P1, "Work")];
        let mut h = harness_sized(
            opened(&list, P1, PasswordStatus::NotStored),
            egui::vec2(SIZE[0], 1600.0),
        );
        let server = h.get_by_label("DNS: Use the server's DNS");
        assert_eq!(server.accesskit_node().role(), Role::RadioButton);
        assert!(h.query_by_label("Add server to DNS servers").is_none());
        assert!(h.query_by_label("Add domain to Search domains").is_none());
        assert!(h.query_by_label_contains("These servers answer").is_none());
        h.get_by_label("DNS: Use these DNS servers").click();
        h.run();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::SetDnsMode(DnsMode::Custom))
        );
        assert!(h.query_by_label(text::DNS_HELP).is_some());
        h.get_by_label("Add server to DNS servers").click();
        h.run();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::AddDnsEntry(DnsList::Servers))
        );
        let row = h.get_by_label("DNS servers, server 1");
        assert_eq!(row.accesskit_node().role(), Role::TextInput);
        assert!(
            h.query_by_label("Remove server 1 from DNS servers")
                .is_some()
        );
        h.get_by_label("Add domain to Search domains").click();
        h.run();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::AddDnsEntry(DnsList::SearchDomains))
        );
        assert!(h.query_by_label("Search domains, domain 1").is_some());
        // Save with empty rows: each row's error is its description.
        h.state_mut().state.update(SettingsMsg::Save);
        h.run();
        h.run();
        assert_eq!(
            h.get_by_label("DNS servers, server 1")
                .accesskit_node()
                .description()
                .as_deref(),
            Some("Required")
        );
        h.get_by_label("Remove domain 1 from Search domains")
            .click();
        h.run();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::RemoveDnsEntry(DnsList::SearchDomains, 0))
        );
        assert!(h.query_by_label("Search domains, domain 1").is_none());
    }

    /// T49: with a read-only store every control is disabled, except the sidebar items (task 027:
    /// the History section only reads; task 042: the sidebar).
    #[test]
    fn read_only_nodes_disabled() {
        let mut ui1 = opened(&[profile(P1, "Work")], P1, PasswordStatus::Stored);
        let _ = ui1.state.update(SettingsMsg::Worker(JobResult {
            list: Vec::new(),
            read_only: Some(ReadOnlyCause::Unavailable),
            outcome: Outcome::Loaded,
        }));
        let h = harness(ui1);
        let mut seen = 0;
        for node in h.root().children_recursive() {
            let n = node.accesskit_node();
            let tab = matches!(
                n.label().as_deref(),
                Some("Profiles" | "Trusted" | "History" | "General")
            );
            if ROLES.contains(&n.role()) && !tab {
                seen += 1;
                assert!(n.is_disabled(), "{:?} {:?}", n.role(), n.label());
            }
            if tab {
                assert!(!n.is_disabled(), "{:?}", n.label());
            }
        }
        // Task 042 (D4): no Profile left, so the empty state's `+` and `Import…` are the
        // controls (Duplicate and Delete are not drawn there).
        assert!(seen >= 2, "{seen}");
        assert!(h.get_by_label("Add Profile").accesskit_node().is_disabled());
        assert!(h.get_by_label("Import…").accesskit_node().is_disabled());
        assert!(
            h.query_by_label_contains("Profiles are read-only")
                .is_some()
        );
    }

    /// T50: Return in a field saves; in a prompt Return answers the default, Escape cancels.
    #[test]
    fn return_saves_escape_cancels() {
        let mut ui1 = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
        *edit_name(&mut ui1.state) = "Work 2".into();
        let mut h = harness(ui1);
        h.get_by_label("Name").focus();
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert!(
            h.state().sent.contains(&SettingsMsg::Save),
            "{:?}",
            h.state().sent
        );

        let mut h = harness(opened(
            &[profile(P1, "Work")],
            P1,
            PasswordStatus::NotStored,
        ));
        let _ = h.state_mut().state.update(SettingsMsg::DeleteClicked);
        h.run();
        h.key_press(Key::Escape);
        h.run();
        assert_eq!(h.state().sent, [SettingsMsg::Answer(PromptChoice::Cancel)]);
        let _ = h.state_mut().state.update(SettingsMsg::DeleteClicked);
        h.state_mut().sent.clear();
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().sent, [SettingsMsg::Answer(PromptChoice::Confirm)]);
    }

    /// T51: the typed password is masked in the AccessKit tree and egui keeps no undo copy.
    #[test]
    fn password_masked_undo_cleared() {
        let mut ui1 = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
        let _ = ui1.state.update(SettingsMsg::SetRemember(true));
        let mut h = harness(ui1);
        let node = h.get_by_label("Password");
        node.focus();
        node.type_text(PW);
        h.run();
        assert_eq!(h.state().state.form().password.as_str(), PW);
        let n = h.get_by_label("Password");
        assert_eq!(n.accesskit_node().role(), Role::PasswordInput);
        let value = n.accesskit_node().value().unwrap_or_default();
        assert!(!value.contains(PW), "{value}");
        for node in h.root().children_recursive() {
            let n = node.accesskit_node();
            for t in [n.label(), n.value(), n.description()]
                .into_iter()
                .flatten()
            {
                assert!(!t.contains(PW), "{t}");
            }
        }
        let state = egui::text_edit::TextEditState::load(&h.ctx, password_id()).unwrap();
        let undoer = state.undoer();
        assert!(!undoer.is_in_flux());
        assert!(!undoer.has_undo(&(egui::text::CCursorRange::default(), String::new())));
        // Stored (task 042): `In Keychain`, no password field and nothing masked.
        let h = harness(opened(&[profile(P1, "Work")], P1, PasswordStatus::Stored));
        assert_in_keychain(&h, "Password");
    }

    /// The row `label` is `In Keychain`: the text is drawn, no password input is labelled
    /// `label`, and no node's label, value or placeholder holds a bullet (task 042).
    fn assert_in_keychain(h: &Harness<'_, Ui1>, label: &str) {
        assert!(
            h.query_all_by_label(text::IN_KEYCHAIN).next().is_some(),
            "{label}"
        );
        for node in h.root().children_recursive() {
            let n = node.accesskit_node();
            assert!(
                !(n.role() == Role::PasswordInput && n.label().as_deref() == Some(label)),
                "{label} field drawn"
            );
            for t in [n.label(), n.value(), n.placeholder().map(str::to_owned)]
                .into_iter()
                .flatten()
            {
                assert!(!t.contains('•'), "{t}");
            }
        }
    }

    /// Task 019 T47: the typed TOTP secret is masked in the AccessKit tree, egui keeps no undo
    /// copy, Return sends Save, and a stored secret shows `In Keychain` (task 042).
    #[test]
    fn totp_masked_undo_cleared() {
        const KEY: &str = "PLANTEDKEYQQQQQQ";
        let ui1 = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
        let mut h = harness(ui1);
        let node = h.get_by_label("TOTP secret");
        node.focus();
        node.type_text(KEY);
        h.run();
        assert_eq!(h.state().state.form().totp.as_str(), KEY);
        let n = h.get_by_label("TOTP secret");
        assert_eq!(n.accesskit_node().role(), Role::PasswordInput);
        for node in h.root().children_recursive() {
            let n = node.accesskit_node();
            for t in [n.label(), n.value(), n.description()]
                .into_iter()
                .flatten()
            {
                assert!(!t.contains("PLANTED"), "{t}");
            }
        }
        let state = egui::text_edit::TextEditState::load(&h.ctx, totp_id()).unwrap();
        let undoer = state.undoer();
        assert!(!undoer.is_in_flux());
        assert!(!undoer.has_undo(&(egui::text::CCursorRange::default(), String::new())));
        h.key_press(Key::Enter);
        h.run();
        assert!(
            h.state().sent.contains(&SettingsMsg::Save),
            "{:?}",
            h.state().sent
        );
        // Stored: `In Keychain`, no field, `Remove TOTP` sends its message (a tall harness, so
        // `Remove TOTP` is on screen without scrolling the editor).
        let mut h = harness_sized(
            opened_totp(
                &[profile(P1, "Work")],
                P1,
                PasswordStatus::NotStored,
                TotpStatus::Stored,
            ),
            egui::vec2(SIZE[0], 1400.0),
        );
        // Task 042: `In Keychain`, no TOTP field and nothing masked.
        assert_in_keychain(&h, "TOTP secret");
        h.get_by_label("Remove TOTP").click();
        h.run();
        assert_eq!(h.state().sent, [SettingsMsg::RemoveTotpClicked]);
    }

    /// §2: the active Profile's row is marked `• connected` (r1 note N3).
    #[test]
    fn active_row_marked() {
        let mut ui1 = opened(
            &[profile(P1, "Work"), profile(P2, "Home")],
            P1,
            PasswordStatus::NotStored,
        );
        let _ = ui1.state.update(SettingsMsg::Active(Some(id(P1))));
        let h = harness(ui1);
        assert!(h.query_by_label("Work • connected").is_some());
        assert!(h.query_by_label("Home").is_some());
        assert!(h.query_by_label("Home • connected").is_none());
    }

    /// Task 033: the import sheet's fixed texts.
    /// Draws `texts` after `theme::install`, once in each appearance (task 042, F2): the
    /// harness panics on a missing glyph, so the default fonts survive `install`.
    fn glyphs_after_install(texts: &[String]) {
        use ocui_core::theme::Appearance;
        let texts = texts.to_vec();
        let mut h = Harness::builder()
            .with_context_setup(theme::install)
            .build_ui(move |ui| {
                for t in &texts {
                    ui.label(t);
                }
            });
        for a in [Appearance::Light, Appearance::Dark] {
            let _ = theme::apply(&h.ctx, a);
            h.run();
        }
    }

    fn import_texts() -> Vec<String> {
        use ocui_core::import::{ImportError as E, Why};
        use ocui_core::settings_model::text;
        let mut texts = Vec::new();
        for e in [
            E::TooLarge,
            E::NotUtf8,
            E::Dtd,
            E::Entity,
            E::ExternalReference,
            E::TooDeep,
            E::TooManyEntries,
            E::NotAnyConnectProfile,
            E::Malformed,
            E::ControlChar,
            E::MissingQuote,
            E::Empty,
            E::NoServer,
            E::MoreThanOneServer,
            E::NotOpenconnectCommand,
            E::ShellSyntax,
            E::NotRegularFile,
            E::Io(std::io::ErrorKind::NotFound),
            E::NoCiscoProfiles,
        ] {
            texts.push(text::import_error_text(e).to_owned());
        }
        for w in [
            Why::UnsupportedElement,
            Why::UnsupportedOption,
            Why::SecretOption,
            Why::NotPinSha256,
            Why::MissingValue,
            Why::Overridden,
            Why::ServerHasPath,
            Why::RepeatedElement,
            Why::NestedElement,
            Why::Duplicate,
            Why::OverCap,
        ] {
            texts.push(text::import_why_text(w));
        }
        texts.extend(
            [
                text::READING,
                text::NOTHING_FOUND,
                "Import…",
                "Import Profiles",
                "Choose AnyConnect file…",
                "Find AnyConnect profiles",
                "openconnect command line",
                "Read",
                "Username for Profiles without one",
                "Not imported",
                "… and 5 more",
            ]
            .map(str::to_owned),
        );
        texts.extend(PREVIEW_HEADERS.map(str::to_owned));
        texts.extend(NOT_IMPORTED_HEADERS.map(str::to_owned));
        texts.push(text::cap_note(2));
        texts.push(text::username_needed(2));
        texts.push(text::imported_banner(2));
        texts
    }

    /// Every fixed text the window can show has glyphs in egui's bundled font (the harness
    /// panics on a missing glyph).
    #[test]
    fn fixed_texts_have_glyphs() {
        use ocui_core::credentials::{CredentialError, PasswordRule};
        use ocui_core::profile::{Reason, StoreError};
        use ocui_core::settings_model::{KeychainOp, keychain_banner, text};
        let mut texts: Vec<String> = Vec::new();
        let fields = [
            FormField::Name,
            FormField::Server,
            FormField::Protocol,
            FormField::Username,
            FormField::AuthGroup,
            FormField::ReconnectTimeout,
            FormField::Password,
        ];
        let reasons = [
            Reason::Empty,
            Reason::TooLong,
            Reason::ControlChar,
            Reason::Whitespace,
            Reason::LeadingDash,
            Reason::NotUnique,
            Reason::NotInList,
            Reason::OutOfRange,
            Reason::BadFormat,
            Reason::Scheme,
            Reason::UserInfo,
            Reason::Query,
            Reason::Fragment,
            Reason::EmptyHost,
            Reason::BadHost,
            Reason::UnclosedBracket,
            Reason::BadPort,
            Reason::BadPath,
        ];
        for f in fields {
            for r in reasons {
                texts.push(text::field_text(f, r).to_owned());
            }
        }
        for r in [
            PasswordRule::Empty,
            PasswordRule::TooLong,
            PasswordRule::LineBreak,
            PasswordRule::Nul,
            PasswordRule::InvalidUtf8,
        ] {
            texts.push(text::password_text(r).to_owned());
        }
        for op in [
            KeychainOp::Set,
            KeychainOp::Remove,
            KeychainOp::Move,
            KeychainOp::RemoveOld,
            KeychainOp::RemoveCookie,
        ] {
            for e in [
                CredentialError::Locked,
                CredentialError::AccessDenied,
                CredentialError::Other(1),
            ] {
                texts.push(keychain_banner(op, e));
            }
        }
        for e in [
            StoreError::ReadOnly,
            StoreError::TooManyProfiles,
            StoreError::NotFound(id(P1)),
            StoreError::Io(std::io::ErrorKind::PermissionDenied),
            StoreError::Encode,
        ] {
            texts.extend(text::store_banner(&e));
        }
        texts.push(text::read_only_banner(&ReadOnlyCause::Unavailable));
        texts.extend(
            [
                text::ACTIVE_NOTE,
                text::AT_CAP,
                text::DISCONNECT_FIRST,
                text::IN_KEYCHAIN,
                text::CHANGE,
                text::CANCEL,
                text::CHANGE_PASSWORD,
                text::CHANGE_TOTP,
                text::CANCEL_PASSWORD,
                text::CANCEL_TOTP,
                text::EMPTY_STATE,
                ACTIVE_MARK,
                TITLE,
                "Delete \"x\"? Its saved password is removed too.",
                "Forget the saved password for \"x\"? Its saved session is removed too.",
                "Save changes to \"x\"?",
                "Profile deleted; its Keychain items could not be removed: Keychain error",
                "Password not forgotten: Keychain error",
                "Select a Profile, or add one with +.",
            ]
            .map(str::to_owned),
        );
        texts.extend(Protocol::ALL.map(|p| protocol_label(p).to_owned()));
        texts.extend(import_texts());
        glyphs_after_install(&texts);
    }

    /// T17 (task 021): every fixed text of the General section has glyphs in egui's bundled
    /// font (the harness panics on a missing glyph).
    #[test]
    fn general_texts_have_glyphs() {
        let mut texts: Vec<String> = [
            text::GENERAL,
            text::OPEN_AT_LOGIN,
            text::NEEDS_APPROVAL,
            text::INSTALLED_ONLY,
            text::OPEN_LOGIN_ITEMS,
        ]
        .map(str::to_owned)
        .to_vec();
        for e in [
            LoginItemError::AlreadyRegistered,
            LoginItemError::JobNotFound,
            LoginItemError::LaunchDeniedByUser,
            LoginItemError::InvalidSignature,
            LoginItemError::Other(-1),
        ] {
            texts.push(text::login_item_error_text(e));
        }
        texts.push(text::unknown_status_text(UnknownStatus(9)));
        glyphs_after_install(&texts);
    }

    /// Task 024 T27: the recorder is labelled, reads the stored shortcut in words, is a
    /// focusable button, and its texts (every key's glyph and the messages) have glyphs.
    #[test]
    fn hotkey_recorder_accessible() {
        use ocui_core::hotkey::{Key, Modifiers, Refusal, Shortcut};
        use ocui_core::settings_model::hotkey::{
            CLEAR, CLEAR_LABEL, EMPTY_TEXT, LABEL, RECORDING_TEXT,
        };
        let s = Shortcut::parse("ctrl+alt+cmd+KeyV").unwrap();
        let mut h = harness(general(with_app(
            ocui_core::settings::AppSettings::default().with_hotkey(Some(s)),
        )));
        h.run();
        let node = h.get_by_label(LABEL);
        let ak = node.accesskit_node();
        assert_eq!(ak.role(), egui::accesskit::Role::Button);
        assert_eq!(ak.value().as_deref(), Some("Control Option Command V"));
        assert!(h.query_by_label(CLEAR_LABEL).is_some());
        assert_eq!(h.state().state.view().hotkey.field, "Ctrl+Opt+Cmd+V");
        // Keyboard-reachable: focused, then Space presses it (Record).
        h.get_by_label(LABEL).focus();
        h.run();
        assert!(h.get_by_label(LABEL).accesskit_node().is_focused());
        h.key_press(egui::Key::Space);
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::Hotkey(HotkeyMsg::Record))
        );
        assert_eq!(h.state().state.view().hotkey.field, RECORDING_TEXT);
        let h = harness(general(with_app(
            ocui_core::settings::AppSettings::default(),
        )));
        assert_eq!(h.state().state.view().hotkey.field, EMPTY_TEXT);
        assert_eq!(h.get_by_label(LABEL).accesskit_node().value(), None);
        let mut texts: Vec<String> = [LABEL, CLEAR, CLEAR_LABEL, EMPTY_TEXT, RECORDING_TEXT]
            .map(str::to_owned)
            .to_vec();
        for r in [
            Refusal::NoModifier,
            Refusal::OnlyShift,
            Refusal::Reserved,
            Refusal::UnsupportedKey,
            Refusal::Unavailable,
        ] {
            texts.push(r.text().to_owned());
        }
        for k in Key::ALL {
            let all = Shortcut::new(Modifiers::new(true, true, true, true), k).unwrap();
            texts.push(all.label());
            texts.push(all.words());
        }
        let mut g = Harness::new_ui(|ui| {
            for t in &texts {
                ui.label(t);
            }
        });
        g.run();
    }

    /// The window over Work and Home, Work selected, with `app` as the app settings.
    fn with_app(app: ocui_core::settings::AppSettings) -> Ui1 {
        let mut ui1 = opened(
            &[profile(P1, "Work"), profile(P2, "Home")],
            P1,
            PasswordStatus::NotStored,
        );
        let _ = ui1.state.update(SettingsMsg::App(Box::new(
            ocui_core::settings_model::AppSnapshot::of(app, None),
        )));
        ui1
    }

    /// `ui1` with the General section selected (task 042).
    fn general(mut ui1: Ui1) -> Ui1 {
        let _ = ui1.state.update(SettingsMsg::Tab(SettingsTab::General));
        ui1
    }

    /// T28 (task 022, §4c): the default row's `★` is labelled `default`; `Make Default` and
    /// `Connect on launch` are labelled; the new texts have glyphs.
    #[test]
    fn star_label_default_and_controls_labelled() {
        let app = || ocui_core::settings::AppSettings::new(id(P2), true);
        let h = harness(with_app(app()));
        let stars: Vec<_> = h
            .root()
            .children_recursive()
            .filter(|n| n.accesskit_node().label().as_deref() == Some(text::DEFAULT_LABEL))
            .collect();
        assert_eq!(stars.len(), 1);
        assert!(h.query_by_label(text::MAKE_DEFAULT).is_some());
        // Task 042: `Connect on launch` is in the General section.
        let h = harness(general(with_app(app())));
        assert!(h.query_by_label(text::CONNECT_ON_LAUNCH).is_some());
        assert!(
            h.query_by_label_contains("Connects Home when the app starts")
                .is_some()
        );
        let texts = [
            text::connects_on_launch("Work"),
            text::settings_not_saved(ocui_core::settings_model::AppJobError::NoDefault),
            text::settings_unreadable(&ocui_core::settings::SettingsLoadError::TooLarge),
        ];
        let mut g = Harness::new_ui(|ui| {
            for t in &texts {
                ui.label(t);
            }
        });
        g.run();
    }

    /// T29 (task 022): the button and checkbox follow the view and send their messages.
    #[test]
    fn launch_controls_follow_view() {
        // Tall enough that the whole editor (with the Routing and DNS sections of tasks 025 /
        // 026) is on screen without scrolling (clicks land).
        let tall = egui::vec2(SIZE[0], 1800.0);
        // No Default Profile: the checkbox is disabled, Make Default (Work) enabled.
        // Task 042: `Connect on launch` is in the General section, `Make Default` in Profiles.
        let h = harness(general(with_app(
            ocui_core::settings::AppSettings::default(),
        )));
        assert!(
            h.get_by_label(text::CONNECT_ON_LAUNCH)
                .accesskit_node()
                .is_disabled()
        );
        let mut h = harness_sized(with_app(ocui_core::settings::AppSettings::default()), tall);
        assert!(
            !h.get_by_label(text::MAKE_DEFAULT)
                .accesskit_node()
                .is_disabled()
        );
        h.get_by_label(text::MAKE_DEFAULT).click();
        h.run();
        assert!(h.state().sent.contains(&SettingsMsg::MakeDefault));

        // Work is the default: its Make Default is disabled; the toggle enabled (in General).
        let h = harness_sized(
            with_app(ocui_core::settings::AppSettings::new(id(P1), false)),
            tall,
        );
        assert!(
            h.get_by_label(text::MAKE_DEFAULT)
                .accesskit_node()
                .is_disabled()
        );
        let mut h = harness(general(with_app(ocui_core::settings::AppSettings::new(
            id(P1),
            false,
        ))));
        assert!(
            !h.get_by_label(text::CONNECT_ON_LAUNCH)
                .accesskit_node()
                .is_disabled()
        );
        h.get_by_label(text::CONNECT_ON_LAUNCH).click();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::SetConnectOnLaunch(true))
        );
    }

    /// T52: a 64-char name is cut in the list and whole in the Name field.
    #[test]
    fn long_name_truncated() {
        let long = format!("{}Z", "W".repeat(63));
        let h = harness(opened(&[profile(P1, &long)], P1, PasswordStatus::NotStored));
        let name = h.get_by_label("Name");
        assert_eq!(
            name.accesskit_node().value().as_deref(),
            Some(long.as_str())
        );
        let row = h
            .root()
            .children_recursive()
            .find(|n| {
                n.accesskit_node().role() == Role::Button
                    && n.accesskit_node()
                        .label()
                        .is_some_and(|l| l.contains("WWWW"))
            })
            .unwrap();
        assert!(row.rect().width() <= LIST_WIDTH + 1.0, "{:?}", row.rect());
    }

    /// Sends an AccessKit `SetValue` to the node labelled `label` (an assistive client's edit:
    /// no focus, no key events).
    fn set_value(h: &mut Harness<'_, Ui1>, label: &str, value: &str) {
        use egui::accesskit::{Action, ActionData, ActionRequest};
        let (node, tree) = h.get_by_label(label).accesskit_node().locate();
        h.event(egui::Event::AccessKitActionRequest(ActionRequest {
            action: Action::SetValue,
            target_tree: tree,
            target_node: node,
            data: Some(ActionData::Value(value.into())),
        }));
        h.run();
    }

    /// Reads one buffer of the editor.
    type Read = fn(&SettingsState) -> String;

    /// The editor's text fields by label, and how to read each buffer.
    const TEXT_FIELDS: [(&str, Read); 6] = [
        ("Name", |s| s.form().fields.name.clone()),
        ("Server", |s| s.form().fields.server.clone()),
        ("Username", |s| s.form().fields.username.clone()),
        ("Auth group", |s| s.form().fields.auth_group.clone()),
        ("Reconnect timeout (seconds)", |s| {
            s.form().fields.reconnect_timeout.clone()
        }),
        ("Password", |s| s.form().password.as_str().to_owned()),
    ];

    /// The window states for [`set_value_follows_state`]: name, state, and whether the text
    /// fields and the password take an edit.
    fn ax_states() -> Vec<(&'static str, Ui1, bool, bool)> {
        let list = || [profile(P1, "Work"), profile(P2, "Home")];
        let remember_on = || {
            let mut u = opened(&list(), P1, PasswordStatus::NotStored);
            let _ = u.state.update(SettingsMsg::SetRemember(true));
            u
        };
        let mut read_only = remember_on();
        let _ = read_only.state.update(SettingsMsg::Worker(JobResult {
            list: list().to_vec(),
            read_only: Some(ReadOnlyCause::Unavailable),
            outcome: Outcome::Loaded,
        }));
        let mut busy_status = remember_on();
        let _ = busy_status.state.update(SettingsMsg::Select(id(P2)));
        let mut busy_save = remember_on();
        *edit_name(&mut busy_save.state) = "Work 2".into();
        let _ = busy_save.state.update(SettingsMsg::Save);
        let mut delete_prompt = remember_on();
        let _ = delete_prompt.state.update(SettingsMsg::DeleteClicked);
        let mut forget_prompt = opened(&list(), P1, PasswordStatus::Stored);
        // Task 042: the stored password's field is drawn after `Change`.
        let _ = forget_prompt
            .state
            .update(SettingsMsg::ChangeSecret(SecretKind::Password));
        let _ = forget_prompt.state.update(SettingsMsg::ForgetClicked);
        let mut unsaved_prompt = remember_on();
        *edit_name(&mut unsaved_prompt.state) = "Work 2".into();
        let _ = unsaved_prompt.state.update(SettingsMsg::CloseRequested);
        vec![
            ("read-only", read_only, false, false),
            ("busy: Status", busy_status, false, false),
            ("busy: Save", busy_save, false, false),
            ("prompt: Delete", delete_prompt, false, false),
            ("prompt: Forget", forget_prompt, false, false),
            ("prompt: unsaved", unsaved_prompt, false, false),
            (
                "Remember off",
                opened(&list(), P1, PasswordStatus::NotStored),
                true,
                false,
            ),
            ("editable (control)", remember_on(), true, true),
        ]
    }

    /// T49b (G4, review r1 F2): an AccessKit `SetValue` on each text field and the password
    /// changes its buffer only in a state where the view enables that field; in every other
    /// state the buffer is unchanged and the node is disabled.
    #[test]
    fn set_value_follows_state() {
        let count = ax_states().len();
        for i in 0..count {
            for (label, read) in TEXT_FIELDS {
                // A fresh state per field (the state has no `Clone`: it holds the password).
                let (state, ui1, fields, password) = ax_states().swap_remove(i);
                let mut h = harness(ui1);
                let before = read(&h.state().state);
                let value = "ZZ-AX-EDIT-011";
                set_value(&mut h, label, value);
                let after = read(&h.state().state);
                let allowed = if label == "Password" {
                    password
                } else {
                    fields
                };
                let node = h.get_by_label(label);
                assert_eq!(
                    node.accesskit_node().is_disabled(),
                    !allowed,
                    "{state} {label}"
                );
                if allowed {
                    assert_eq!(after, value, "{state} {label}");
                } else {
                    assert_eq!(after, before, "{state} {label}: edited while disabled");
                }
            }
        }
    }

    /// The window with the import sheet open over `XML` read through the state.
    fn with_sheet() -> Ui1 {
        use ocui_core::import::xml::parse_anyconnect;
        use ocui_core::settings_model::ImportMsg;
        const XML: &str = "<AnyConnectProfile><ServerList>\
            <HostEntry><HostName>Alpha</HostName><HostAddress>a.example.com</HostAddress></HostEntry>\
            <HostEntry><HostName>Beta</HostName><HostAddress>http://b</HostAddress></HostEntry>\
            <HostEntry><HostName>Gamma</HostName><HostAddress>g.example.com</HostAddress></HostEntry>\
            </ServerList><Extra/></AnyConnectProfile>";
        let list = [profile(P1, "Work")];
        let mut ui1 = opened(&list, P1, PasswordStatus::NotStored);
        let _ = ui1.state.update(SettingsMsg::OpenImport);
        let fx = ui1.state.update(SettingsMsg::Import(ImportMsg::Find));
        let seq = match fx.as_slice() {
            [SettingsEffect::Run(job)] => match job.as_ref() {
                ocui_core::settings_model::Job::ReadImport { seq, .. } => *seq,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        };
        let _ = ui1.state.update(worker(
            &list,
            Outcome::ImportRead {
                seq,
                result: parse_anyconnect(XML.as_bytes()),
            },
        ));
        ui1
    }

    /// T70 (§4c a11y): the sheet's controls are labelled; checkboxes by Profile name; headers
    /// are there.
    #[test]
    fn import_sheet_controls_labelled() {
        let ui1 = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
        let h = harness(ui1);
        assert!(h.query_by_label("Import…").is_some());
        let h = harness(with_sheet());
        for label in [
            "Choose AnyConnect file…",
            "Find AnyConnect profiles",
            "Read",
            "Import",
            "Cancel",
        ] {
            assert!(
                h.query_by_role_and_label(Role::Button, label).is_some(),
                "{label}"
            );
        }
        for label in [
            "openconnect command line",
            "Username for Profiles without one",
        ] {
            assert!(
                h.query_all_by_label(label).any(|n| matches!(
                    n.accesskit_node().role(),
                    Role::TextInput | Role::MultilineTextInput
                )),
                "{label}"
            );
        }
        for header in PREVIEW_HEADERS.iter().chain(&NOT_IMPORTED_HEADERS) {
            assert!(
                h.query_all_by_role_and_label(Role::Label, header)
                    .next()
                    .is_some(),
                "{header}"
            );
        }
        let boxes: Vec<String> = h
            .root()
            .children_recursive()
            .filter(|n| matches!(n.accesskit_node().role(), Role::CheckBox | Role::Switch))
            .map(|n| n.accesskit_node().label().unwrap_or_default())
            .collect();
        assert_eq!(
            boxes,
            [
                "Remember password",
                "Kill switch",
                "Allow local network",
                "Alpha",
                "Gamma"
            ],
            "the editor's three switches (task 032 adds the kill-switch two; task 042 moved General's two to its section; task 045 makes them `Switch`), then one check box per row"
        );
        let rows: Vec<String> = h
            .root()
            .children_recursive()
            .filter(|n| n.accesskit_node().role() == Role::CheckBox)
            .map(|n| n.accesskit_node().label().unwrap_or_default())
            .collect();
        assert_eq!(
            rows,
            ["Alpha", "Gamma"],
            "the preview rows stay check boxes"
        );
        assert!(
            h.query_by_label_contains("server_url: scheme is not https")
                .is_some()
        );
        assert!(h.query_by_role_and_label(Role::Label, "Extra").is_some());
    }

    /// T71: the sheet's clicks become its messages.
    #[test]
    fn import_sheet_clicks_send_messages() {
        use ocui_core::settings_model::ImportMsg;
        let mut h = harness(with_sheet());
        h.get_by_role_and_label(Role::CheckBox, "Alpha").click();
        h.run();
        h.get_by_role_and_label(Role::Button, "Read").click();
        h.run();
        h.get_by_role_and_label(Role::Button, "Cancel").click();
        h.run();
        let sent = &h.state().sent;
        assert_eq!(
            sent.as_slice(),
            [
                SettingsMsg::Import(ImportMsg::Toggle(0, false)),
                SettingsMsg::Import(ImportMsg::Read),
                SettingsMsg::Import(ImportMsg::Cancel),
            ]
        );
        let mut h = harness(with_sheet());
        let Some(ocui_core::settings_model::ImportEdit {
            username: Text::Edit(u),
            ..
        }) = h.state_mut().state.edit().import
        else {
            panic!()
        };
        "bob".clone_into(u);
        h.run();
        h.get_by_role_and_label(Role::Button, "Import").click();
        h.run();
        assert_eq!(
            h.state().sent.last(),
            Some(&SettingsMsg::Import(ImportMsg::Import))
        );
    }
    /// The window after the login item's first read answered `status` (app in /Applications).
    fn with_login(status: Result<LoginItemStatus, UnknownStatus>) -> Ui1 {
        with_login_at(status, ocui_core::login_item::AppLocation::Applications)
    }

    /// The window after the login item's first read answered `status` at `location`.
    fn with_login_at(
        status: Result<LoginItemStatus, UnknownStatus>,
        location: ocui_core::login_item::AppLocation,
    ) -> Ui1 {
        let mut ui1 = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
        let read = ui1.login_read;
        let fx = ui1
            .state
            .update(SettingsMsg::LoginItemDone(LoginItemResult {
                epoch: read.epoch,
                job: LoginItemJob::Read,
                call: Ok(()),
                status,
                location,
            }));
        assert!(fx.is_empty());
        // Task 042: the General section.
        general(ui1)
    }

    fn checkbox(h: &Harness<'_, Ui1>) -> (bool, bool) {
        let n = h.get_by_label("Open at login");
        let n = n.accesskit_node();
        assert_eq!(n.role(), Role::Switch);
        (
            n.toggled() == Some(egui::accesskit::Toggled::True),
            n.is_disabled(),
        )
    }

    /// T15 (AC2–AC4, §4c accessibility): the General section per status: the checkbox's state,
    /// the note and the button, each an AccessKit node with its label.
    #[test]
    fn general_section_labels() {
        let h = harness(with_login(Ok(LoginItemStatus::RequiresApproval)));
        assert_eq!(checkbox(&h), (true, false));
        assert!(
            h.query_by_label("Needs approval in System Settings > Login Items")
                .is_some()
        );
        let b = h.get_by_label("Open Login Items…");
        assert_eq!(b.accesskit_node().role(), Role::Button);

        let h = harness(with_login_at(
            Ok(LoginItemStatus::NotFound),
            ocui_core::login_item::AppLocation::NotBundled,
        ));
        assert_eq!(checkbox(&h), (false, true));
        assert!(
            h.query_by_label("Available in the installed app only")
                .is_some()
        );
        assert!(h.query_by_label("Open Login Items…").is_none());

        // Task 021.01: `notFound` in /Applications is enabled with no note; elsewhere the row
        // says to move the app.
        let h = harness(with_login(Ok(LoginItemStatus::NotFound)));
        assert_eq!(checkbox(&h), (false, false));
        assert!(
            h.query_by_label("Available in the installed app only")
                .is_none()
        );
        let h = harness(with_login_at(
            Ok(LoginItemStatus::NotFound),
            ocui_core::login_item::AppLocation::Elsewhere,
        ));
        assert_eq!(checkbox(&h), (false, true));
        assert!(
            h.query_by_label("Move OpenConnect UI to Applications to open it at login")
                .is_some()
        );

        let h = harness(with_login(Ok(LoginItemStatus::Enabled)));
        assert_eq!(checkbox(&h), (true, false));
        assert!(h.query_by_label("Open Login Items…").is_none());

        let h = harness(with_login(Err(UnknownStatus(9))));
        assert_eq!(checkbox(&h), (false, true));
        assert!(
            h.query_by_label("Open at login status not recognised (code 9)")
                .is_some()
        );
    }

    /// T15: a click on the checkbox sends its new value; `Open Login Items…` sends its message.
    #[test]
    fn general_clicks_send_messages() {
        let mut h = harness(with_login(Ok(LoginItemStatus::NotRegistered)));
        h.get_by_label("Open at login").click();
        h.run();
        assert_eq!(h.state().sent, [SettingsMsg::SetOpenAtLogin(true)]);

        let mut h = harness(with_login(Ok(LoginItemStatus::RequiresApproval)));
        h.get_by_label("Open Login Items…").click();
        h.run();
        assert_eq!(h.state().sent, [SettingsMsg::OpenLoginItems]);

        let mut h = harness(with_login_at(
            Ok(LoginItemStatus::NotFound),
            ocui_core::login_item::AppLocation::Elsewhere,
        ));
        h.get_by_label("Open at login").click();
        h.run();
        assert!(h.state().sent.is_empty(), "disabled");

        // Task 021.01: `notFound` in /Applications sends the click.
        let mut h = harness(with_login(Ok(LoginItemStatus::NotFound)));
        h.get_by_label("Open at login").click();
        h.run();
        assert_eq!(h.state().sent, [SettingsMsg::SetOpenAtLogin(true)]);
    }

    /// Task 029.01 SV `general_has_the_uninstall_button` (§4c): the General section's third
    /// group is `Uninstall OpenConnect UI…`, enabled per the flag, its click reported; with
    /// `None` (no Helper install) there is no button.
    #[test]
    fn general_has_the_uninstall_button() {
        type S = (Ui1, Option<bool>, usize);
        fn h(uninstall: Option<bool>) -> Harness<'static, S> {
            let mut h = Harness::builder()
                .with_size(egui::vec2(SIZE[0], SIZE[1]))
                .with_context_setup(theme::install)
                .build_ui_state(
                    |ui, s: &mut S| {
                        let view = s.0.state.view();
                        let clicked =
                            draw_window(ui, &view, s.0.state.edit(), s.1, &LiveCard::empty())
                                .uninstall;
                        s.2 += usize::from(clicked);
                    },
                    (with_login(Ok(LoginItemStatus::NotRegistered)), uninstall, 0),
                );
            h.run();
            h
        }
        const ACTION: &str = "Uninstall OpenConnect UI…";
        let mut on = h(Some(true));
        let b = on.get_by_label(ACTION);
        assert_eq!(b.accesskit_node().role(), Role::Button);
        assert!(!b.accesskit_node().is_disabled());
        on.get_by_label(ACTION).click();
        on.run();
        assert_eq!(on.state().2, 1);
        let mut off = h(Some(false));
        assert!(off.get_by_label(ACTION).accesskit_node().is_disabled());
        off.get_by_label(ACTION).click();
        off.run();
        assert_eq!(off.state().2, 0);
        let none = h(None);
        assert!(none.query_by_label(ACTION).is_none());
    }

    /// Task 036 T-V2: the `Command-line tool` row shows the command and `Copy` puts it on the
    /// clipboard; without a command it shows the note and no `Copy` button.
    #[test]
    fn cli_tool_row_copies_the_command() {
        use ocui_core::settings_model::text::{CLI_TOOL, CLI_TOOL_NOTE};
        let cmd =
            r#"ln -s "/Applications/OpenConnect UI.app/Contents/MacOS/ocui" ~/.local/bin/ocui"#;
        let mut ui1 = with_login(Ok(LoginItemStatus::Enabled));
        ui1.state.set_cli_command(Some(cmd.to_owned()));
        let mut h = harness(ui1);
        assert!(h.query_by_label(CLI_TOOL).is_some());
        assert!(h.query_by_label(cmd).is_some());
        assert!(h.query_by_label(CLI_TOOL_NOTE).is_none());
        h.get_by_role_and_label(Role::Button, "Copy")
            .click_accesskit();
        let mut copied = Vec::new();
        for _ in 0..4 {
            h.step();
            copied.extend(
                h.output()
                    .platform_output
                    .commands
                    .iter()
                    .filter(|c| matches!(c, egui::OutputCommand::CopyText(_)))
                    .cloned(),
            );
        }
        assert_eq!(copied, [egui::OutputCommand::CopyText(cmd.to_owned())]);
        assert!(h.state().sent.is_empty(), "Copy sends no Settings message");

        let h = harness(with_login(Ok(LoginItemStatus::Enabled)));
        assert!(h.query_by_label(CLI_TOOL).is_some());
        assert!(h.query_by_label(CLI_TOOL_NOTE).is_some());
        assert!(h.query_by_role_and_label(Role::Button, "Copy").is_none());
    }

    /// T16: Tab from `Open at login` reaches `Open Login Items…`.
    #[test]
    fn general_tab_order() {
        let mut h = harness(with_login(Ok(LoginItemStatus::RequiresApproval)));
        h.get_by_label("Open at login").focus();
        h.run();
        assert_eq!(focused_label(&h), "Open at login");
        h.key_press(Key::Tab);
        h.run();
        assert_eq!(focused_label(&h), "Open Login Items…");
    }

    /// The window with `names` trusted and Location `auth` (task 023).
    fn with_trusted(names: &[&str], auth: ocui_core::trust::LocationAuth) -> Ui1 {
        use ocui_core::trust::{Ssid, TrustedList};
        let list = TrustedList::new(names.iter().map(|n| Ssid::parse(n).unwrap()).collect());
        let mut ui1 =
            with_app(ocui_core::settings::AppSettings::default().with_trusted(list.unwrap()));
        let _ = ui1.state.update(SettingsMsg::Location(auth));
        ui1
    }

    /// Selects the Trusted section with its sidebar item (task 042; the collapsing header
    /// before).
    fn open_trusted(h: &mut Harness<'_, Ui1>) {
        h.get_by_role_and_label(Role::Button, "Trusted").click();
        h.run();
        h.state_mut().sent.clear();
    }

    /// T32 (task 023, §4c): the section's controls are labelled, the field's error is its
    /// description; clicks send their messages; the texts have glyphs.
    #[test]
    fn trusted_section_labels() {
        use ocui_core::trust::LocationAuth;
        let mut h = harness_sized(
            with_trusted(&["Home", "Office"], LocationAuth::Authorized),
            egui::vec2(SIZE[0], 1400.0),
        );
        assert!(
            h.query_by_label(text::ADD_CURRENT).is_none(),
            "closed at first"
        );
        open_trusted(&mut h);
        for label in [
            "Trusted network 1",
            "Trusted network 2",
            text::NETWORK_NAME,
            text::ADD_TRUSTED,
            text::ADD_CURRENT,
            text::REMOVE_TRUSTED,
            text::DISCONNECT_ON_TRUSTED,
        ] {
            assert!(h.query_by_label(label).is_some(), "{label}");
        }
        assert!(h.query_by_label(text::LOCATION_NOTE).is_none());
        h.get_by_label("Trusted network 2").click();
        h.run();
        h.get_by_label(text::ADD_TRUSTED).click();
        h.run();
        // `+` with an empty name: the error is the field's description and a label.
        let field = h.get_by_label(text::NETWORK_NAME);
        assert_eq!(
            field.accesskit_node().description(),
            Some("Enter a network name".to_owned())
        );
        assert!(h.query_by_label("Enter a network name").is_some());
        h.get_by_label(text::DISCONNECT_ON_TRUSTED).click();
        h.run();
        assert_eq!(
            h.state().sent,
            [
                SettingsMsg::Trusted(TrustedMsg::Select(1)),
                SettingsMsg::Trusted(TrustedMsg::Add),
                SettingsMsg::Trusted(TrustedMsg::SetDisconnect(true)),
            ]
        );
        let mut texts = vec![
            text::TRUSTED_NETWORKS,
            text::NETWORK_NAME,
            text::ADD_CURRENT,
            text::REMOVE,
            text::DISCONNECT_ON_TRUSTED,
            text::LOCATION_NOTE,
            text::OPEN_PRIVACY,
            text::NOT_ON_WIFI,
            text::ALLOW_LOCATION,
        ];
        texts.extend([
            ocui_core::trust::SsidError::TooLong.text(),
            ocui_core::trust::SsidError::ControlChar.text(),
            ocui_core::trust::SsidError::Duplicate.text(),
            ocui_core::trust::SsidError::TooMany.text(),
        ]);
        let mut g = Harness::new_ui(|ui| {
            for t in &texts {
                ui.label(*t);
            }
        });
        g.run();
    }

    /// T32, AC5: Location denied → the note and `Open Privacy Settings…` show in the Trusted
    /// section; rows are greyed; the button sends its message.
    #[test]
    fn trusted_note_and_greyed_rows() {
        use ocui_core::trust::LocationAuth;
        for auth in [
            LocationAuth::Denied,
            LocationAuth::Restricted,
            LocationAuth::Unknown,
        ] {
            let mut h = harness_sized(with_trusted(&["Home"], auth), egui::vec2(SIZE[0], 1400.0));
            // Task 042: the note shows in the Trusted section (no closed header any more).
            open_trusted(&mut h);
            assert!(h.query_by_label(text::LOCATION_NOTE).is_some(), "{auth:?}");
            let row = h.get_by_label("Trusted network 1");
            assert!(row.accesskit_node().is_disabled());
            for label in [text::ADD_TRUSTED, text::ADD_CURRENT, text::REMOVE_TRUSTED] {
                assert!(
                    h.get_by_label(label).accesskit_node().is_disabled(),
                    "{label}"
                );
            }
            assert!(
                !h.get_by_label(text::DISCONNECT_ON_TRUSTED)
                    .accesskit_node()
                    .is_disabled()
            );
            h.get_by_label(text::OPEN_PRIVACY).click();
            h.run();
            assert_eq!(
                h.state().sent,
                [SettingsMsg::Trusted(TrustedMsg::OpenPrivacy)]
            );
        }
        for auth in [LocationAuth::NotDetermined, LocationAuth::Authorized] {
            let mut h = harness(with_trusted(&["Home"], auth));
            open_trusted(&mut h);
            assert!(h.query_by_label(text::LOCATION_NOTE).is_none(), "{auth:?}");
        }
    }

    /// A window over Work (P1) on the History tab with three sessions loaded (one of a deleted
    /// Profile).
    fn on_history() -> Ui1 {
        use ocui_core::history::{EndKind, GiveUpKind, SessionRecord};
        use ocui_core::settings_model::{HistoryMsg, HistoryOutcome, HistoryResult, SettingsTab};
        let mut ui1 = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
        let req = match ui1
            .state
            .update(SettingsMsg::Tab(SettingsTab::History))
            .pop()
        {
            Some(SettingsEffect::History(r)) => r,
            other => panic!("{other:?}"),
        };
        let rec = |p: &str, ended_at: u64, end: EndKind| SessionRecord {
            profile_id: id(p),
            started_at: 0,
            ended_at,
            bytes_in: 12_400_000,
            bytes_out: 1_100_000,
            end,
        };
        let records = vec![
            (rec(P1, 10, EndKind::Disconnected), 0),
            (
                rec("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa9", 30, EndKind::Dropped),
                0,
            ),
            (
                rec(
                    P1,
                    5000,
                    EndKind::GaveUp {
                        reason: GiveUpKind::SignInNeeded,
                    },
                ),
                0,
            ),
        ];
        let fx = ui1
            .state
            .update(SettingsMsg::History(HistoryMsg::Done(HistoryResult {
                epoch: req.epoch,
                job: req.job,
                outcome: HistoryOutcome::Loaded {
                    records,
                    skipped: 0,
                },
            })));
        assert!(fx.is_empty());
        ui1
    }

    /// T58 (AC5, §4c accessibility): the sidebar, the table's headers, the rows newest first, `Clear History` and its confirm.
    #[test]
    fn history_tab_draws_table() {
        use ocui_core::settings_model::{HistoryMsg, SettingsTab};
        // The Profiles section: the sidebar is there and `History` sends `Tab(History)`.
        let mut h = harness(opened(
            &[profile(P1, "Work")],
            P1,
            PasswordStatus::NotStored,
        ));
        assert!(
            h.query_by_role_and_label(Role::Button, "Profiles")
                .is_some()
        );
        h.get_by_role_and_label(Role::Button, "History").click();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::Tab(SettingsTab::History))
        );
        assert!(
            h.query_by_label("Name").is_none(),
            "the editor is not drawn on History"
        );

        let mut h = harness(on_history());
        for label in HISTORY_HEADERS {
            assert!(h.query_by_label(label).is_some(), "{label}");
        }
        let texts: Vec<String> = h
            .root()
            .children_recursive()
            .filter_map(|n| {
                let n = n.accesskit_node();
                n.label().or_else(|| n.value())
            })
            .collect();
        let pos = |t: &str| {
            // The last match: task 045's sidebar card also reads `Disconnected`.
            texts
                .iter()
                .rposition(|x| x == t)
                .unwrap_or_else(|| panic!("{t}"))
        };
        // Newest first: the give-up (ended 5000), the deleted Profile's (30), the disconnect (10).
        assert!(pos("Gave up: sign-in needed") < pos("deleted Profile"));
        assert!(pos("deleted Profile") < pos("Disconnected"));
        assert!(texts.iter().any(|t| t == "1h 23m"));
        assert!(texts.iter().any(|t| t == "12.4 MB"));
        assert!(texts.iter().any(|t| t == "1970-01-01 00:00"));
        assert!(h.query_by_label("Name").is_none());

        h.get_by_label(CLEAR_HISTORY).click();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::History(HistoryMsg::ClearClicked))
        );
        assert!(
            h.query_by_label("Clear all 3 sessions? This can't be undone.")
                .is_some()
        );
        h.get_by_label("Cancel").click();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::History(HistoryMsg::CancelClear))
        );
        assert!(h.query_by_label_contains("Clear all").is_none());

        // Escape and Return answer `Cancel`.
        for key in [Key::Escape, Key::Enter] {
            let mut h = harness(on_history());
            h.get_by_label(CLEAR_HISTORY).click();
            h.run();
            h.state_mut().sent.clear();
            h.key_press(key);
            h.run();
            assert_eq!(
                h.state().sent,
                vec![SettingsMsg::History(HistoryMsg::CancelClear)],
                "{key:?}"
            );
        }

        // The confirm's `Clear History` sends `ConfirmClear`.
        let mut h = harness(on_history());
        h.get_by_label(CLEAR_HISTORY).click();
        h.run();
        let confirm = h
            .get_all_by_label(CLEAR_HISTORY)
            .last()
            .unwrap()
            .accesskit_node()
            .id();
        h.get_by(|n| n.id() == confirm).click();
        h.run();
        assert!(
            h.state()
                .sent
                .contains(&SettingsMsg::History(HistoryMsg::ConfirmClear))
        );
    }

    /// T59: every fixed text of the History tab has glyphs in egui's bundled fonts (the harness
    /// panics on a missing glyph); `↓` / `↑` have none, so the headers are words.
    #[test]
    fn history_texts_have_glyphs() {
        use ocui_core::settings_model::history::{
            CONFIRM_UNREADABLE, DELETED_PROFILE, NO_SESSIONS, UNREADABLE,
        };
        let mut texts: Vec<String> = HISTORY_HEADERS
            .iter()
            .chain(&[
                CLEAR_HISTORY,
                "Cancel",
                "Profiles",
                "Trusted",
                "History",
                "General",
                NO_SESSIONS,
                UNREADABLE,
                DELETED_PROFILE,
                CONFIRM_UNREADABLE,
                "Clear all 200 sessions? This can't be undone.",
                "Agent quit",
                "Reconnected",
                "Suspended",
                "Dropped",
            ])
            .map(|s| (*s).to_owned())
            .collect();
        texts.push("12.4 MB 999 B 1h 23m 59s 1970-01-01 00:00".to_owned());
        glyphs_after_install(&texts);
    }

    /// Task 029 SV-helper-row-labels / SV-helper-row-states: the row's label and buttons per
    /// health and running op, each button a labelled AccessKit button, Tab order Install /
    /// Update then Remove, and a click returns its op.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one table of row states, then the running, note, click and Tab checks"
    )]
    fn helper_row_states_and_labels() {
        use ocui_core::helper_setup::{HelperHealth as H, HelperOp, HelperSetup};
        use ocui_core::ipc::Version;
        const APP: Version = Version {
            major: 0,
            minor: 1,
            patch: 0,
        };
        const OLD: Version = Version {
            major: 0,
            minor: 0,
            patch: 9,
        };
        type Row = ocui_core::helper_setup::HelperRowView;
        fn h(row: Row) -> Harness<'static, (Row, Vec<HelperOp>)> {
            let mut h = Harness::new_ui_state(
                |ui, s: &mut (Row, Vec<HelperOp>)| {
                    if let Some(op) = helper_row(ui, &s.0) {
                        s.1.push(op);
                    }
                },
                (row, Vec::new()),
            );
            h.run();
            h
        }
        let at = |health: H| {
            let mut s = HelperSetup::new();
            s.on_check(health);
            s
        };
        let outdated = H::Outdated {
            helper: Some(OLD),
            app: APP,
        };
        let cases: [(HelperSetup, &str, &[&str]); 6] = [
            (at(H::Checking), "Helper: Checking…", &[]),
            (at(H::Missing), "Helper: Not installed", &["Install…"]),
            (
                at(outdated),
                "Helper: Outdated (0.0.9, app 0.1.0)",
                &["Update…", "Remove…"],
            ),
            (
                at(H::Outdated {
                    helper: None,
                    app: APP,
                }),
                "Helper: Outdated (unknown, app 0.1.0)",
                &["Update…", "Remove…"],
            ),
            (
                at(H::Ok(APP)),
                "Helper: Installed, version 0.1.0",
                &["Remove…"],
            ),
            (
                at(H::NotResponding),
                "Helper: Not responding",
                &["Install…", "Remove…"],
            ),
        ];
        for (setup, label, buttons) in cases {
            let harness = h(setup.row());
            assert!(harness.query_by_label(label).is_some(), "{label}");
            for b in ["Install…", "Update…", "Remove…"] {
                let found = harness.query_by_label(b);
                assert_eq!(found.is_some(), buttons.contains(&b), "{label}: {b}");
                if let Some(n) = found {
                    assert_eq!(n.accesskit_node().role(), Role::Button);
                    assert!(!n.accesskit_node().is_disabled(), "{label}: {b}");
                }
            }
        }
        // Running: the op's text and disabled buttons; a click does nothing.
        for (health, op, text) in [
            (H::Missing, HelperOp::Install, "Helper: Installing…"),
            (outdated, HelperOp::Update, "Helper: Updating…"),
            (H::Ok(APP), HelperOp::Remove, "Helper: Removing…"),
        ] {
            let mut s = at(health);
            s.request(op);
            let mut harness = h(s.row());
            assert!(harness.query_by_label(text).is_some(), "{text}");
            for b in ["Install…", "Update…", "Remove…"] {
                if let Some(n) = harness.query_by_label(b) {
                    assert!(n.accesskit_node().is_disabled(), "{text}: {b}");
                    n.click();
                }
            }
            harness.run();
            assert!(harness.state().1.is_empty(), "{text}");
        }
        // The failure note.
        let mut s = at(H::Missing);
        s.request(HelperOp::Install);
        s.on_done(
            HelperOp::Install,
            ocui_core::helper_setup::InstallOutcome::Failed(ocui_core::helper_setup::FailCode(3)),
        );
        let harness = h(s.row());
        assert!(
            harness
                .query_by_label("Helper install failed (exit 3)")
                .is_some()
        );
        // Clicks return their op.
        let mut harness = h(at(outdated).row());
        harness.get_by_label("Update…").click();
        harness.run();
        harness.get_by_label("Remove…").click();
        harness.run();
        assert_eq!(harness.state().1, [HelperOp::Update, HelperOp::Remove]);
        // Tab order: Update… then Remove….
        let mut harness = h(at(outdated).row());
        harness.get_by_label("Update…").focus();
        harness.run();
        harness.key_press(Key::Tab);
        harness.run();
        let focused = harness
            .root()
            .children_recursive()
            .find(|n| n.accesskit_node().is_focused())
            .and_then(|n| n.accesskit_node().label())
            .unwrap_or_default();
        assert_eq!(focused, "Remove…");
    }

    // ---- Task 042: the sidebar, toggles, `In Keychain`, header, empty state, layout. ----

    const TALL: egui::Vec2 = egui::vec2(SIZE[0], 1400.0);

    /// A window over Work and Home with one Trusted network, `auth`, the login item
    /// `RequiresApproval` (so `Open Login Items…` is drawn), a CLI command and Home as the
    /// Default Profile, on `tab`.
    fn full(tab: SettingsTab, auth: ocui_core::trust::LocationAuth) -> Ui1 {
        let mut ui1 = with_trusted(&["Home"], auth);
        let read = ui1.login_read;
        let _ = ui1
            .state
            .update(SettingsMsg::LoginItemDone(LoginItemResult {
                epoch: read.epoch,
                job: LoginItemJob::Read,
                call: Ok(()),
                status: Ok(LoginItemStatus::RequiresApproval),
                location: ocui_core::login_item::AppLocation::Applications,
            }));
        ui1.state.set_cli_command(Some("ln -s a b".to_owned()));
        let _ = ui1.state.update(SettingsMsg::Tab(tab));
        ui1
    }

    fn label_of(n: &egui_kittest::Node<'_>) -> String {
        n.accesskit_node().label().unwrap_or_default()
    }

    /// AC 1, §13 line 1: the sidebar lists exactly the four sections in order; each click
    /// selects its section, which shows its own controls and none of the others'.
    #[test]
    fn sidebar_lists_four_sections() {
        use ocui_core::trust::LocationAuth;
        let markers = [
            (SettingsTab::Profiles, "Add Profile"),
            (SettingsTab::Trusted, "Network name"),
            (SettingsTab::History, CLEAR_HISTORY),
            (SettingsTab::General, "Open at login"),
        ];
        let mut h = harness_sized(full(SettingsTab::Profiles, LocationAuth::Authorized), TALL);
        let items: Vec<String> = h
            .root()
            .children_recursive()
            .filter(|n| {
                n.accesskit_node().role() == Role::Button
                    && n.rect().max.x <= METRICS.sidebar_width + 1.0
            })
            .map(|n| label_of(&n))
            .collect();
        assert_eq!(items, ["Profiles", "Trusted", "History", "General"]);
        for (tab, marker) in [markers[1], markers[2], markers[3], markers[0]] {
            let label = text::SECTIONS
                .iter()
                .find(|(t, _)| *t == tab)
                .map(|(_, l)| *l)
                .unwrap();
            h.state_mut().sent.clear();
            h.get_by_role_and_label(Role::Button, label).click();
            h.run();
            assert_eq!(h.state().sent, [SettingsMsg::Tab(tab)], "{label}");
            assert_eq!(h.state().state.view().history.tab, tab);
            for (other, m) in markers {
                assert_eq!(
                    h.query_all_by_label(m).next().is_some(),
                    other == tab,
                    "{label}: {m}"
                );
            }
            let _ = marker;
        }
    }

    /// §4c keyboard: arrows move between the sidebar items, Space selects one, Tab goes on to
    /// the section, and the sidebar precedes the section in Tab order.
    #[test]
    fn sidebar_keyboard_reach() {
        use ocui_core::trust::LocationAuth;
        let mut h = harness_sized(full(SettingsTab::Profiles, LocationAuth::Authorized), TALL);
        h.get_by_role_and_label(Role::Button, "Profiles").focus();
        h.run();
        for want in ["Trusted", "History", "General"] {
            h.key_press(Key::ArrowDown);
            h.run();
            assert_eq!(focused_label(&h), want);
        }
        h.key_press(Key::Space);
        h.run();
        assert_eq!(h.state().sent, [SettingsMsg::Tab(SettingsTab::General)]);
        h.key_press(Key::Tab);
        h.run();
        assert_eq!(focused_label(&h), "Open at login");
        let mut h = harness_sized(full(SettingsTab::Profiles, LocationAuth::Authorized), TALL);
        h.get_by_label("Add Profile").focus();
        h.run();
        h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Tab);
        h.run();
        assert_eq!(focused_label(&h), "General");
    }

    /// AC 2: every control the task names is in its section and in no other.
    #[test]
    fn controls_per_section() {
        use ocui_core::trust::LocationAuth;
        let table: [(SettingsTab, &[&str]); 4] = [
            (
                SettingsTab::Profiles,
                &[
                    "Name",
                    "Server",
                    "Protocol",
                    "Username",
                    "Auth group",
                    "Reconnect timeout (seconds)",
                    "Clear",
                    "Save",
                    "Revert",
                    text::MAKE_DEFAULT,
                    "Add Profile",
                    "Duplicate",
                    "Delete",
                    "Import…",
                ],
            ),
            (
                SettingsTab::Trusted,
                &[
                    text::NETWORK_NAME,
                    text::ADD_TRUSTED,
                    text::ADD_CURRENT,
                    text::REMOVE_TRUSTED,
                    text::DISCONNECT_ON_TRUSTED,
                ],
            ),
            (SettingsTab::History, &[CLEAR_HISTORY]),
            (
                SettingsTab::General,
                &[
                    text::OPEN_AT_LOGIN,
                    text::OPEN_LOGIN_ITEMS,
                    text::CONNECT_ON_LAUNCH,
                    ocui_core::settings_model::hotkey::LABEL,
                    text::CLI_COPY,
                ],
            ),
        ];
        for (tab, own) in table {
            let h = harness_sized(full(tab, LocationAuth::Authorized), TALL);
            for (other, labels) in table {
                for l in labels {
                    assert_eq!(
                        h.query_all_by_label(l).next().is_some(),
                        other == tab,
                        "{tab:?}: {l}"
                    );
                }
            }
            let _ = own;
        }
        let h = harness_sized(full(SettingsTab::Trusted, LocationAuth::Denied), TALL);
        assert!(h.query_by_label(text::OPEN_PRIVACY).is_some());
        let h = harness_sized(full(SettingsTab::Profiles, LocationAuth::Denied), TALL);
        assert!(h.query_by_label(text::OPEN_PRIVACY).is_none());
    }

    /// AC 3, §13 line 4: each of the six booleans is a toggle (an AccessKit check box with its
    /// label and state); a click and Space send its message; a disabled one sends nothing.
    #[test]
    fn toggles_flip_settings() {
        use ocui_core::trust::LocationAuth;
        type Make = fn() -> Ui1;
        let table: [(&str, Make, SettingsMsg); 6] = [
            (
                text::OPEN_AT_LOGIN,
                || with_login(Ok(LoginItemStatus::NotRegistered)),
                SettingsMsg::SetOpenAtLogin(true),
            ),
            (
                text::CONNECT_ON_LAUNCH,
                || {
                    general(with_app(ocui_core::settings::AppSettings::new(
                        id(P1),
                        false,
                    )))
                },
                SettingsMsg::SetConnectOnLaunch(true),
            ),
            (
                text::DISCONNECT_ON_TRUSTED,
                || {
                    let mut u = with_trusted(&["Home"], LocationAuth::Authorized);
                    let _ = u.state.update(SettingsMsg::Tab(SettingsTab::Trusted));
                    u
                },
                SettingsMsg::Trusted(TrustedMsg::SetDisconnect(true)),
            ),
            (
                "Remember password",
                || opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored),
                SettingsMsg::SetRemember(true),
            ),
            (
                "Kill switch",
                || opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored),
                SettingsMsg::SetKillSwitch(true),
            ),
            (
                "Allow local network",
                || {
                    let mut u = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
                    let _ = u.state.update(SettingsMsg::SetKillSwitch(true));
                    u
                },
                SettingsMsg::SetAllowLan(true),
            ),
        ];
        for (label, make, msg) in table {
            let mut h = harness_sized(make(), TALL);
            let n = h.get_by_label(label);
            assert_eq!(n.accesskit_node().role(), Role::Switch, "{label}");
            assert_eq!(
                n.accesskit_node().toggled(),
                Some(egui::accesskit::Toggled::False),
                "{label}"
            );
            n.click();
            h.run();
            assert!(
                h.state().sent.contains(&msg),
                "{label}: {:?}",
                h.state().sent
            );
            let mut h = harness_sized(make(), TALL);
            h.get_by_label(label).focus();
            h.run();
            h.key_press(Key::Space);
            h.run();
            assert!(h.state().sent.contains(&msg), "{label} (Space)");
        }
        // On side: `Kill switch` shown on.
        let mut u = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
        let _ = u.state.update(SettingsMsg::SetKillSwitch(true));
        let h = harness_sized(u, TALL);
        assert_eq!(
            h.get_by_label("Kill switch").accesskit_node().toggled(),
            Some(egui::accesskit::Toggled::True)
        );
        // Disabled: `Allow local network` while the kill switch is off.
        let mut h = harness_sized(
            opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored),
            TALL,
        );
        let n = h.get_by_label("Allow local network");
        assert!(n.accesskit_node().is_disabled());
        n.click();
        h.run();
        assert!(h.state().sent.is_empty(), "{:?}", h.state().sent);
    }

    /// AC 4, §13 line 5: a stored secret shows `In Keychain` and nothing of it; `Change` shows
    /// the empty masked field; `Cancel` shows `In Keychain` again.
    #[test]
    fn in_keychain_change_cancel() {
        for (kind, field, change, cancel) in [
            (
                SecretKind::Password,
                "Password",
                text::CHANGE_PASSWORD,
                text::CANCEL_PASSWORD,
            ),
            (
                SecretKind::Totp,
                "TOTP secret",
                text::CHANGE_TOTP,
                text::CANCEL_TOTP,
            ),
        ] {
            let ui1 = opened_totp(
                &[profile(P1, "Work")],
                P1,
                PasswordStatus::Stored,
                TotpStatus::Stored,
            );
            let mut h = harness_sized(ui1, TALL);
            assert_in_keychain(&h, field);
            h.get_by_label(change).click();
            h.run();
            assert_eq!(h.state().sent, [SettingsMsg::ChangeSecret(kind)]);
            let n = h.get_by_label(field);
            assert_eq!(n.accesskit_node().role(), Role::PasswordInput);
            assert_eq!(n.accesskit_node().value().unwrap_or_default(), "");
            h.get_by_label(cancel).click();
            h.run();
            assert_eq!(
                h.state().sent,
                [
                    SettingsMsg::ChangeSecret(kind),
                    SettingsMsg::CancelChange(kind)
                ]
            );
            assert_in_keychain(&h, field);
            assert!(h.query_by_label(cancel).is_none());
        }
    }

    /// §13 line 6: no Profile: the empty state, `+` sends `Add`, `Import…` is there, Duplicate
    /// and Delete are not drawn.
    #[test]
    fn empty_state_shows_add() {
        let mut ui1 = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
        let _ = ui1.state.update(SettingsMsg::Worker(JobResult {
            list: Vec::new(),
            read_only: None,
            outcome: Outcome::Loaded,
        }));
        assert!(ui1.state.view().empty);
        let mut h = harness(ui1);
        assert!(h.query_by_label(text::EMPTY_STATE).is_some());
        assert!(h.query_by_label("Import…").is_some());
        assert!(h.query_by_label("Duplicate").is_none());
        assert!(h.query_by_label("Delete").is_none());
        h.get_by_label("Add Profile").click();
        h.run();
        assert_eq!(h.state().sent, [SettingsMsg::Add]);
        assert!(
            h.query_by_label(text::EMPTY_STATE).is_none(),
            "the draft's editor"
        );
    }

    /// The nodes labelled `full` after hovering the first of them (the tooltip adds one).
    fn hovered_count(h: &mut Harness<'_, Ui1>, full: &str) -> usize {
        let before = h.query_all_by_label(full).count();
        h.query_all_by_label(full)
            .find(|n| n.accesskit_node().role() != Role::TextInput)
            .unwrap()
            .hover();
        h.run();
        let after = h.query_all_by_label(full).count();
        assert!(after > before, "{full}: no tooltip ({before} → {after})");
        after
    }

    /// §13 line 7, §8: a 200-char name and server typed through the fields are truncated in
    /// the header with the full text on hover; a 64-char saved name in the list too.
    #[test]
    fn long_name_truncated_with_hover() {
        let name = "W".repeat(200);
        let server = format!("{}.example.com", "s".repeat(188));
        assert_eq!(server.chars().count(), 200);
        let mut h = harness(opened(
            &[profile(P1, "Work")],
            P1,
            PasswordStatus::NotStored,
        ));
        set_value(&mut h, "Name", &name);
        h.run();
        set_value(&mut h, "Server", &server);
        h.run();
        assert_eq!(h.state().state.form().fields.name.chars().count(), 200);
        let pane = SIZE[0] - METRICS.sidebar_width - LIST_WIDTH;
        for full in [name.as_str(), server.as_str()] {
            let n = h
                .query_all_by_label(full)
                .find(|n| n.accesskit_node().role() == Role::Label)
                .unwrap();
            assert!(n.rect().width() <= pane, "{full}: {:?}", n.rect());
            hovered_count(&mut h, full);
        }
        let long = format!("{}Z", "W".repeat(63));
        let mut h = harness(opened(&[profile(P1, &long)], P1, PasswordStatus::NotStored));
        let row = h
            .root()
            .children_recursive()
            .find(|n| {
                n.accesskit_node().role() == Role::Button
                    && n.accesskit_node()
                        .label()
                        .is_some_and(|l| l.contains("WWWW"))
            })
            .unwrap();
        assert!(row.rect().width() <= LIST_WIDTH + 1.0);
        row.hover();
        h.run();
        assert!(
            h.query_all_by_label(&long)
                .any(|n| n.accesskit_node().role() == Role::Label),
            "no tooltip with the full name"
        );
    }

    /// §8: at the minimum size no two controls overlap and none passes the window's width,
    /// in every section; the detail pane is ≥ 360 points wide and scrolls to its last button.
    #[test]
    fn min_size_nothing_overlaps() {
        use ocui_core::trust::LocationAuth;
        let roles = [
            Role::Button,
            Role::TextInput,
            Role::PasswordInput,
            Role::CheckBox,
            Role::Switch,
            Role::ComboBox,
            Role::RadioButton,
        ];
        for (tab, _) in text::SECTIONS {
            let h = harness_sized(
                full(tab, LocationAuth::Denied),
                egui::vec2(MIN_SIZE[0], MIN_SIZE[1]),
            );
            let rects: Vec<(String, egui::Rect)> = h
                .root()
                .children_recursive()
                .filter(|n| roles.contains(&n.accesskit_node().role()))
                .map(|n| (label_of(&n), n.rect()))
                .collect();
            assert!(rects.len() >= 2, "{tab:?}");
            for (i, (a, ra)) in rects.iter().enumerate() {
                assert!(ra.max.x <= MIN_SIZE[0] + 0.5, "{tab:?}: {a} {ra:?}");
                for (b, rb) in &rects[i + 1..] {
                    let overlap = ra.shrink(0.5).intersect(rb.shrink(0.5));
                    assert!(
                        !overlap.is_positive(),
                        "{tab:?}: {a} {ra:?} overlaps {b} {rb:?}"
                    );
                }
            }
        }
        // Task 045 (r2 F2d): at the minimum size the detail pane is at least 360 points wide
        // and its last button (`Make Default`) comes into view by scrolling the pane.
        let detail_left = METRICS.sidebar_width + LIST_WIDTH;
        assert!(MIN_SIZE[0] - detail_left >= 360.0);
        let mut h = harness_sized(
            full(SettingsTab::Profiles, LocationAuth::Denied),
            egui::vec2(MIN_SIZE[0], MIN_SIZE[1]),
        );
        let name = h.get_by_label("Name").rect();
        assert!(name.left() >= detail_left, "{name:?}");
        let last = h.get_by_label(text::MAKE_DEFAULT).rect();
        assert!(last.top() >= MIN_SIZE[1], "already in view: {last:?}");
        let over = egui::pos2(detail_left + 180.0, MIN_SIZE[1] / 2.0);
        h.hover_at(over);
        h.run();
        for _ in 0..10 {
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -400.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            });
            h.run();
        }
        let last = h.get_by_label(text::MAKE_DEFAULT).rect();
        assert!(
            last.top() >= 0.0 && last.bottom() <= MIN_SIZE[1],
            "not reached: {last:?}"
        );
    }

    /// D5: the unsaved-changes prompt is drawn from every section; the Clear History confirm
    /// too.
    #[test]
    fn prompt_drawn_in_every_section() {
        for tab in [
            SettingsTab::Trusted,
            SettingsTab::History,
            SettingsTab::General,
        ] {
            let mut ui1 = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
            edit_name(&mut ui1.state).push('x');
            let _ = ui1.state.update(SettingsMsg::Tab(tab));
            let _ = ui1.state.update(SettingsMsg::CloseRequested);
            let prompt = ui1.state.view().prompt.unwrap();
            let h = harness(ui1);
            assert!(h.query_by_label(&prompt.text).is_some(), "{tab:?}");
            for (_, label) in &prompt.buttons {
                assert!(
                    h.query_all_by_label(label).next().is_some(),
                    "{tab:?}: {label}"
                );
            }
        }
        let mut ui1 = on_history();
        let _ = ui1
            .state
            .update(SettingsMsg::History(HistoryMsg::ClearClicked));
        let question = ui1.state.view().history.confirm.unwrap();
        let h = harness(ui1);
        assert!(h.query_by_label(&question).is_some());
    }

    /// §13 line 3, §8: an appearance change while the import sheet, the unsaved-changes
    /// prompt or the Clear History confirm is open re-themes it and it stays open.
    #[test]
    fn sheet_rethemes_and_stays() {
        use ocui_core::theme::Appearance;
        type Shown = fn(&SettingsView) -> Option<String>;
        let mut prompt = opened(&[profile(P1, "Work")], P1, PasswordStatus::NotStored);
        edit_name(&mut prompt.state).push('x');
        let _ = prompt.state.update(SettingsMsg::CloseRequested);
        let mut confirm = on_history();
        let _ = confirm
            .state
            .update(SettingsMsg::History(HistoryMsg::ClearClicked));
        let cases: [(&str, Ui1, Shown); 3] = [
            ("sheet", with_sheet(), |_| {
                Some("Import Profiles".to_owned())
            }),
            ("prompt", prompt, |v| {
                v.prompt.as_ref().map(|p| p.text.clone())
            }),
            ("confirm", confirm, |v| v.history.confirm.clone()),
        ];
        for (name, ui1, shown) in cases {
            let marker = shown(&ui1.state.view()).unwrap();
            let mut h = harness(ui1);
            assert!(h.query_by_label(&marker).is_some(), "{name}");
            let _ = theme::apply(&h.ctx, Appearance::Light);
            h.run();
            for a in [Appearance::Dark, Appearance::Light] {
                assert!(theme::apply(&h.ctx, a), "{name}");
                h.run();
                assert!(h.query_by_label(&marker).is_some(), "{name} {a:?}");
                assert_eq!(
                    shown(&h.state().state.view()),
                    Some(marker.clone()),
                    "{name}"
                );
                assert_eq!(
                    h.ctx.global_style().visuals.dark_mode,
                    a == Appearance::Dark,
                    "{name}"
                );
            }
        }
    }

    /// Task 046 T27: the list scrolls a row into view once per reveal number.
    #[test]
    fn reveal_due_table() {
        let (a, b) = (id(P1), id(P2));
        for (last, reveal, row, want) in [
            (None, Some((a, 1)), a, true),
            (Some(1), Some((a, 1)), a, false),
            (Some(1), Some((a, 2)), a, true),
            (None, Some((a, 1)), b, false),
            (None, None, a, false),
            (Some(1), None, a, false),
        ] {
            assert_eq!(
                reveal_due(last, reveal, row),
                want,
                "{last:?} {reveal:?} {row}"
            );
        }
    }

    /// Task 046 T28 (AC4 scrolled into view): after a duplicate of a long list, the copy (the
    /// last row) lies inside the list's visible area; before it, it did not.
    #[test]
    fn saved_row_scrolled_into_view() {
        let ids: Vec<String> = (0..40)
            .map(|n| format!("aaaaaaaa-aaaa-4aaa-8aaa-{n:012x}"))
            .collect();
        let mut list: Vec<Profile> = ids[..39]
            .iter()
            .enumerate()
            .map(|(n, i)| profile(i, &format!("Profile {n:02}")))
            .collect();
        let ui1 = opened(&list, &ids[0], PasswordStatus::NotStored);
        let mut h = harness(ui1);
        let visible = |h: &Harness<'_, Ui1>, label: &str| {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(SIZE[0], SIZE[1]));
            h.query_all_by_label(label)
                .filter(|n| n.accesskit_node().role() == Role::Button)
                .any(|n| screen.contains_rect(n.rect()))
        };
        assert!(
            !visible(&h, "Profile 38"),
            "the last row starts out of view"
        );
        list.push(profile(&ids[39], "Zz copy"));
        let _ = h
            .state_mut()
            .state
            .update(worker(&list, Outcome::Duplicated(id(&ids[39]))));
        assert_eq!(h.state().state.view().reveal, Some((id(&ids[39]), 1)));
        h.run();
        assert!(visible(&h, "Zz copy"), "the revealed row is in view");
    }

    /// Task 046 T29 (§4c): the General section's `Show in Dock while a window is open` toggle:
    /// a labelled check box with its toggled state, its click sends the new value, disabled
    /// without a writable snapshot; the note under it.
    #[test]
    fn show_in_dock_toggle() {
        let node = |h: &Harness<'_, Ui1>| {
            let n = h.get_by_label(text::SHOW_IN_DOCK);
            let n = n.accesskit_node();
            assert_eq!(n.role(), Role::Switch);
            (
                n.toggled() == Some(egui::accesskit::Toggled::True),
                n.is_disabled(),
            )
        };
        for on in [true, false] {
            let mut h = harness(general(with_app(
                ocui_core::settings::AppSettings::default().with_show_in_dock(on),
            )));
            assert_eq!(node(&h), (on, false), "{on}");
            assert!(h.query_by_label(text::DOCK_NOTE).is_some());
            h.get_by_label(text::SHOW_IN_DOCK).click();
            h.run();
            assert_eq!(h.state().sent, [SettingsMsg::SetShowInDock(!on)], "{on}");
        }
        // No snapshot yet: checked (the default), disabled, a click sends nothing.
        let mut h = harness(general(opened(
            &[profile(P1, "Work")],
            P1,
            PasswordStatus::NotStored,
        )));
        assert_eq!(node(&h), (true, true));
        h.get_by_label(text::SHOW_IN_DOCK).click();
        h.run();
        assert!(h.state().sent.is_empty(), "disabled");
    }

    // ---- Task 045 ----

    /// The menu model over `list` (same ids and names), `connected` connected when given.
    fn menu_of(list: &[Profile], connected: Option<&str>) -> LiveCard {
        use ocui_core::ipc::TunnelState;
        use ocui_core::profile::{Auth, ProfileName};
        use ocui_core::ui_model::{ProfileEntry, UiModel};
        let t = std::time::Instant::now();
        let entries = list
            .iter()
            .map(|p| ProfileEntry {
                id: p.id(),
                name: ProfileName::try_from(p.fields().name().as_str()).unwrap(),
                auth: Auth::Password,
                address: None,
            })
            .collect();
        let mut m = UiModel::new(entries, false, t);
        let _ = m.on_state(TunnelState::Idle {}, t, 0);
        if let Some(c) = connected {
            let _ = m.on_state(
                TunnelState::Connected {
                    profile_id: id(c),
                    ip: "10.0.0.7".parse().unwrap(),
                    since: 0,
                },
                t,
                0,
            );
        }
        LiveCard::of(&m.view(t))
    }

    fn texts_of(h: &Harness<'_, Ui1>) -> Vec<crate::ui::render_tests::DrawnText> {
        crate::ui::render_tests::drawn_texts(h)
    }

    fn palette_of(h: &Harness<'_, Ui1>) -> &'static ocui_core::theme::Palette {
        if h.ctx.global_style().visuals.dark_mode {
            &ocui_core::theme::DARK
        } else {
            &ocui_core::theme::LIGHT
        }
    }

    /// AC3: the sidebar: the app name and version, the four sections (in order, inside the
    /// sidebar, the count as description for Profiles and Trusted), and the live card.
    #[test]
    fn sidebar_mark_counts_and_card() {
        use ocui_core::trust::LocationAuth;
        let list = [profile(P1, "Work"), profile(P2, "Home")];
        let mut ui1 = opened(&list, P1, PasswordStatus::NotStored);
        ui1.live = menu_of(&list, Some(P1));
        let h = harness(ui1);
        let texts: Vec<String> = texts_of(&h).into_iter().map(|t| t.text).collect();
        for t in [
            APP_NAME,
            &format!("v{}", env!("CARGO_PKG_VERSION")),
            "Connected · Work",
            "up 0m",
        ] {
            assert!(texts.iter().any(|x| x == t), "{t}: {texts:?}");
        }
        let items: Vec<(String, Option<String>)> = h
            .root()
            .children_recursive()
            .filter(|n| {
                n.accesskit_node().role() == Role::Button
                    && n.rect().max.x <= METRICS.sidebar_width + 1.0
            })
            .map(|n| (label_of(&n), n.accesskit_node().description()))
            .collect();
        assert_eq!(
            items,
            [
                ("Profiles".to_owned(), Some("2".to_owned())),
                ("Trusted".to_owned(), Some("0".to_owned())),
                ("History".to_owned(), None),
                ("General".to_owned(), None),
            ]
        );
        // Two trusted networks: Trusted's count is 2.
        let h = harness(with_trusted(&["Home", "Office"], LocationAuth::Authorized));
        let n = h.get_by_role_and_label(Role::Button, "Trusted");
        assert_eq!(n.accesskit_node().description().as_deref(), Some("2"));
        // Idle: the card reads `Disconnected` alone, no uptime.
        let h = harness(opened(&list, P1, PasswordStatus::NotStored));
        let texts: Vec<String> = texts_of(&h).into_iter().map(|t| t.text).collect();
        assert!(texts.iter().any(|x| x == "Disconnected"));
        assert!(!texts.iter().any(|x| x.starts_with("up ")));
    }

    /// AC3: the list: a dot per row (`ok` for the connected Profile, `dot_off` for the
    /// other), the server in monospace, `Add Profile` pinned to the column's bottom at the
    /// default and the minimum height, with 30 Profiles too.
    #[test]
    fn list_rows_dots_and_pinned_add() {
        let list = [profile(P1, "Work"), profile(P2, "Home")];
        let mut ui1 = opened(&list, P1, PasswordStatus::NotStored);
        ui1.live = menu_of(&list, Some(P1));
        let h = harness(ui1);
        let p = palette_of(&h);
        let mut dots = Vec::new();
        for c in &h.output().shapes {
            crate::ui::render_tests::walk(&c.shape, &mut |shape| {
                if let egui::Shape::Circle(c) = shape {
                    dots.push((c.center, c.fill));
                }
            });
        }
        let row = |label: &str| h.get_by_role_and_label(Role::Button, label).rect();
        let dot_in = |r: egui::Rect| dots.iter().find(|(c, _)| r.contains(*c)).map(|(_, f)| *f);
        assert_eq!(dot_in(row("Work")), Some(theme::color(p.ok)));
        assert_eq!(dot_in(row("Home")), Some(theme::color(p.dot_off)));
        let server = texts_of(&h)
            .into_iter()
            .find(|t| t.text == "https://vpn.example.com")
            .expect("server line");
        assert_eq!(server.family, egui::FontFamily::Monospace);
        assert!((server.size - 13.0).abs() < 0.01);
        for (n, height) in [
            (2, SIZE[1]),
            (2, MIN_SIZE[1]),
            (30, SIZE[1]),
            (30, MIN_SIZE[1]),
        ] {
            let many: Vec<Profile> = (0..n)
                .map(|i| {
                    profile(
                        &format!("aaaaaaaa-aaaa-4aaa-8aaa-{i:012}"),
                        &format!("P{i:02}"),
                    )
                })
                .collect();
            let first = "aaaaaaaa-aaaa-4aaa-8aaa-000000000000";
            let h = harness_sized(
                opened(&many, first, PasswordStatus::NotStored),
                egui::vec2(SIZE[0], height),
            );
            let add = h.get_by_label(ADD_PROFILE_LABEL).rect();
            assert!(
                add.bottom() >= height - 24.0 && add.bottom() <= height,
                "{n} Profiles, {height}: {add:?}"
            );
            assert!(
                add.left() >= METRICS.sidebar_width
                    && add.right() <= METRICS.sidebar_width + LIST_WIDTH
            );
        }
    }

    /// AC3, F4: the detail pane: the title at 24 points, the state line, the Uptime and
    /// Reconnect policy cards; not connected: `Not connected` and `—`; no traffic card (§3).
    #[test]
    fn detail_cards_and_keychain_rows() {
        let fields = ProfileFields::parse(&ProfileInput {
            name: "Work".into(),
            server_url: "vpn.example.com".into(),
            username: "alice".into(),
            reconnect_timeout_secs: Some(300),
            ..ProfileInput::default()
        })
        .unwrap();
        let list = [Profile::new(id(P1), fields), profile(P2, "Home")];
        let mut ui1 = opened_totp(&list, P1, PasswordStatus::Stored, TotpStatus::Stored);
        ui1.live = menu_of(&list, Some(P1));
        let h = harness(ui1);
        let texts = texts_of(&h);
        let has = |t: &str| texts.iter().any(|x| x.text == t);
        assert!(
            texts
                .iter()
                .any(|t| t.text == "Work" && (t.size - 24.0).abs() < 0.01)
        );
        for t in [
            "Connected · 10.0.0.7",
            text::UPTIME,
            "up 0m",
            text::RECONNECT_POLICY,
            text::AUTOMATIC,
            "openconnect timeout 300 s",
        ] {
            assert!(has(t), "{t}");
        }
        assert!(
            !texts
                .iter()
                .any(|t| t.text.contains("Received") || t.text.contains("sent"))
        );
        // Not connected (Home selected): `Not connected`, the uptime `—`, the default timeout.
        let mut ui1 = opened(&list, P2, PasswordStatus::NotStored);
        ui1.live = menu_of(&list, Some(P1));
        let h = harness(ui1);
        let texts = texts_of(&h);
        let has = |t: &str| texts.iter().any(|x| x.text == t);
        for t in [
            text::NOT_CONNECTED,
            text::NO_UPTIME,
            "openconnect default timeout",
        ] {
            assert!(has(t), "{t}");
        }
    }

    /// AC3 (Q2): `Edit` moves the focus to the `Name` field and sends no message.
    #[test]
    fn edit_focuses_name() {
        let mut h = harness(opened(
            &[profile(P1, "Work")],
            P1,
            PasswordStatus::NotStored,
        ));
        h.get_by_role_and_label(Role::Button, text::EDIT).click();
        h.run();
        assert_eq!(focused_label(&h), "Name");
        assert_eq!(h.state().sent, []);
        assert_eq!(h.state().menu, []);
    }

    /// AC3 (Q3): Connect/Disconnect sends the selected Profile's menu click and no message;
    /// a disabled item gives a disabled button that sends nothing; no menu item → no button.
    #[test]
    fn connect_button_sends_profile_click() {
        let list = [profile(P1, "Work"), profile(P2, "Home")];
        // Idle: `Connect` for Work.
        let mut ui1 = opened(&list, P1, PasswordStatus::NotStored);
        ui1.live = menu_of(&list, None);
        let mut h = harness(ui1);
        h.get_by_role_and_label(Role::Button, text::CONNECT).click();
        h.run();
        assert_eq!(h.state().menu, [MenuId::Profile(id(P1))]);
        assert_eq!(h.state().sent, []);
        // Connected: `Disconnect` for Work.
        let mut ui1 = opened(&list, P1, PasswordStatus::NotStored);
        ui1.live = menu_of(&list, Some(P1));
        let mut h = harness(ui1);
        h.get_by_role_and_label(Role::Button, text::DISCONNECT)
            .click();
        h.run();
        assert_eq!(h.state().menu, [MenuId::Profile(id(P1))]);
        // Home while Work is connected: its item is disabled (task 043), so is the button.
        let mut ui1 = opened(&list, P2, PasswordStatus::NotStored);
        ui1.live = menu_of(&list, Some(P1));
        let mut h = harness(ui1);
        let b = h.get_by_role_and_label(Role::Button, text::CONNECT);
        assert!(b.accesskit_node().is_disabled());
        b.click();
        h.run();
        assert_eq!(h.state().menu, []);
        // No live data (no menu item): no button.
        let h = harness(opened(&list, P1, PasswordStatus::NotStored));
        assert!(
            h.query_by_role_and_label(Role::Button, text::CONNECT)
                .is_none()
        );
        assert!(
            h.query_by_role_and_label(Role::Button, text::DISCONNECT)
                .is_none()
        );
    }

    /// AC3, §13 line 3: a stored password and TOTP secret render `In Keychain` (twice, in the
    /// `ok_text` colour); a secret typed after `Change` and then cancelled is in no drawn text.
    #[test]
    fn stored_secrets_render_in_keychain_only() {
        const SECRET: &str = "hunter2-SECRET-045";
        let list = [profile(P1, "Work")];
        let mut h = harness_sized(
            opened_totp(&list, P1, PasswordStatus::Stored, TotpStatus::Stored),
            TALL,
        );
        let p = palette_of(&h);
        let keychain: Vec<_> = texts_of(&h)
            .into_iter()
            .filter(|t| t.text == text::IN_KEYCHAIN)
            .collect();
        assert_eq!(keychain.len(), 2);
        assert!(keychain.iter().all(|t| t.color == theme::color(p.ok_text)));
        h.get_by_label(text::CHANGE_PASSWORD).click();
        h.run();
        h.get_by_label("Password").focus();
        h.run();
        h.event(egui::Event::Text(SECRET.into()));
        h.run();
        assert!(!texts_of(&h).iter().any(|t| t.text.contains("hunter2")));
        h.get_by_label(text::CANCEL_PASSWORD).click();
        h.run();
        assert!(!texts_of(&h).iter().any(|t| t.text.contains("hunter2")));
        assert!(!format!("{:?}", h.state().state).contains("hunter2"));
        assert_eq!(
            texts_of(&h)
                .iter()
                .filter(|t| t.text == text::IN_KEYCHAIN)
                .count(),
            2
        );
    }

    /// AC6 (§4c): the labels of tasks 042, 021, 022, 024, 025, 026, 029.01, 032, 036, 046 and
    /// the import sheet are present in their sections with their roles (the seven toggles as
    /// `Switch`).
    #[test]
    fn labels_from_042_present() {
        use ocui_core::trust::LocationAuth;
        let table: [(SettingsTab, &[(&str, Role)]); 4] = [
            (
                SettingsTab::Profiles,
                &[
                    ("Profiles", Role::Button),
                    ("Trusted", Role::Button),
                    ("History", Role::Button),
                    ("General", Role::Button),
                    ("Add Profile", Role::Button),
                    ("Duplicate", Role::Button),
                    ("Delete", Role::Button),
                    ("Import…", Role::Button),
                    ("Name", Role::TextInput),
                    ("Server", Role::TextInput),
                    ("Protocol", Role::ComboBox),
                    ("Username", Role::TextInput),
                    ("Auth group", Role::TextInput),
                    ("Reconnect timeout (seconds)", Role::TextInput),
                    ("Clear", Role::Button),
                    ("Remember password", Role::Switch),
                    ("Kill switch", Role::Switch),
                    ("Allow local network", Role::Switch),
                    ("Save", Role::Button),
                    ("Revert", Role::Button),
                    (text::MAKE_DEFAULT, Role::Button),
                ],
            ),
            (
                SettingsTab::Trusted,
                &[
                    (text::NETWORK_NAME, Role::TextInput),
                    (text::ADD_TRUSTED, Role::Button),
                    (text::ADD_CURRENT, Role::Button),
                    (text::REMOVE_TRUSTED, Role::Button),
                    (text::DISCONNECT_ON_TRUSTED, Role::Switch),
                ],
            ),
            (SettingsTab::History, &[(CLEAR_HISTORY, Role::Button)]),
            (
                SettingsTab::General,
                &[
                    (text::OPEN_AT_LOGIN, Role::Switch),
                    (text::CONNECT_ON_LAUNCH, Role::Switch),
                    (text::SHOW_IN_DOCK, Role::Switch),
                    (ocui_core::settings_model::hotkey::LABEL, Role::Button),
                    (ocui_core::settings_model::hotkey::CLEAR_LABEL, Role::Button),
                    (text::CLI_COPY, Role::Button),
                ],
            ),
        ];
        for (tab, labels) in table {
            let h = harness_sized(full(tab, LocationAuth::Authorized), TALL);
            for (label, role) in labels {
                assert!(
                    h.query_all_by_label(label)
                        .any(|n| n.accesskit_node().role() == *role),
                    "{tab:?}: {label} as {role:?}"
                );
            }
        }
        // 029.01: the uninstall button, through `draw_window` with the Helper set up.
        let ui1 = full(SettingsTab::General, LocationAuth::Authorized);
        let mut h = Harness::builder()
            .with_size(TALL)
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, s: &mut Ui1| {
                    let view = s.state.view();
                    let _ = draw_window(ui, &view, s.state.edit(), Some(true), &LiveCard::empty());
                },
                ui1,
            );
        h.run();
        let n = h.get_by_label(ocui_core::uninstall::text::ACTION);
        assert_eq!(n.accesskit_node().role(), Role::Button);
    }

    /// §8: a 64-character name (the longest a Profile name may be) and a 200-character server
    /// fit the row's column, with the full values on hover; the header buttons stay in the pane
    /// at the minimum size (the header's own truncation: `long_name_truncated_with_hover`).
    #[test]
    fn long_name_and_host_truncate() {
        let name = format!("{}Z", "W".repeat(63));
        let server = format!("{}example.com", format!("{}.", "h".repeat(60)).repeat(3));
        let fields = ProfileFields::parse(&ProfileInput {
            name: name.clone(),
            server_url: server.clone(),
            username: "alice".into(),
            ..ProfileInput::default()
        })
        .unwrap();
        let list = [Profile::new(id(P1), fields)];
        let mut ui1 = opened(&list, P1, PasswordStatus::NotStored);
        ui1.live = menu_of(&list, None);
        let mut h = harness_sized(ui1, egui::vec2(MIN_SIZE[0], MIN_SIZE[1]));
        let row = h.get_by_role_and_label(Role::Button, &name).rect();
        assert!(
            row.right() <= METRICS.sidebar_width + LIST_WIDTH + 1.0,
            "{row:?}"
        );
        let pane = egui::Rect::from_min_max(
            egui::pos2(METRICS.sidebar_width + LIST_WIDTH, 0.0),
            egui::pos2(MIN_SIZE[0], MIN_SIZE[1]),
        );
        for b in [text::EDIT, text::CONNECT] {
            let r = h.get_by_role_and_label(Role::Button, b).rect();
            assert!(pane.contains_rect(r), "{b}: {r:?}");
        }
        // Elided to their widths: the row's name (15 pt) and server (13 pt), the title (24 pt).
        let shown = format!("https://{server}");
        let texts = texts_of(&h);
        for (what, text, size) in [
            ("row name", &name, 15.0),
            ("title", &name, 24.0),
            ("server", &shown, 13.0),
        ] {
            let t = texts
                .iter()
                .find(|t| t.text == *text && (t.size - size).abs() < 0.01)
                .unwrap_or_else(|| panic!("{what} not drawn"));
            assert!(t.elided, "{what} not elided");
        }
        // The tooltip `name\nserver`: absent before the hover, there after it.
        let tip = format!("{name}\n{shown}");
        assert!(!texts.iter().any(|t| t.text == tip), "tooltip before hover");
        h.get_by_role_and_label(Role::Button, &name).hover();
        h.run();
        h.run();
        assert!(
            texts_of(&h).iter().any(|t| t.text == tip),
            "tooltip after hover"
        );
    }
}
