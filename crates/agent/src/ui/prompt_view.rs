//! The password prompt's egui view (task 012): draws a [`PromptView`] and the field the state
//! hands over ([`Secret`]), and returns the messages the user's input made.
//!
//! Keys (closed rule): at the start of each frame, before any widget runs, the view takes every
//! Return and Escape key press without modifiers out of egui's input, so no focused widget sees
//! them as its own activation. While the dialog waits for input, such a Return gives exactly one
//! `Connect` and such an Escape exactly one `Cancel`, whatever has focus (the field, the
//! checkbox, a button, nothing); while its `Connect` is in flight they give nothing. Space, and a
//! Return or Escape with a modifier, keep egui's own handling: the focused button or checkbox is
//! activated (at most one message per frame).
//!
//! Every control has an AccessKit label: the field `Password`, the checkbox `Remember
//! password`, the buttons `Connect` and `Cancel`. The field takes focus once per
//! [`PromptView::focus`] value (each open and reopen). The field edits a `PasswordBuffer`
//! through [`SecretText`]; after each frame its undo history is cleared (as in the Settings
//! window), so egui keeps no earlier copy of the typed text in its memory.

use egui::{Button, Event, Id, Key, Modifiers, RichText, TextEdit, Ui};
use ocui_core::password_prompt::{FAILED_TEXT, PromptMsg, PromptView};
use ocui_core::settings_model::Secret;

use super::secret_text::SecretText;

/// The window's inner size, in points.
pub const SIZE: [f32; 2] = [380.0, 200.0];

/// The id of the password field.
#[must_use]
pub fn field_id() -> Id {
    Id::unique("password_prompt_field")
}

fn focus_key() -> Id {
    Id::unique("password_prompt_focus")
}

/// Takes every press of `key` without modifiers out of the frame's input; `true` when there was
/// one.
fn take_plain(ui: &Ui, key: Key) -> bool {
    ui.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|e| {
            !matches!(
                e,
                Event::Key { key: k, pressed: true, modifiers, .. }
                    if *k == key && modifiers.matches_exact(Modifiers::NONE)
            )
        });
        i.events.len() != before
    })
}

/// The masked field over `secret`: editable for [`Secret::Edit`]; for [`Secret::Show`] egui gets
/// a read-only copy of the `&str`, disabled and not interactive.
fn field(ui: &mut Ui, secret: Option<Secret<'_>>) -> egui::Response {
    match secret {
        Some(Secret::Edit(buffer)) => ui.add(
            TextEdit::singleline(&mut SecretText(buffer))
                .password(true)
                .id(field_id()),
        ),
        Some(Secret::Show(buffer)) => {
            let mut shown = buffer.as_str();
            ui.add_enabled(
                false,
                TextEdit::singleline(&mut shown)
                    .password(true)
                    .id(field_id())
                    .interactive(false),
            )
        }
        None => {
            let mut shown = "";
            ui.add_enabled(
                false,
                TextEdit::singleline(&mut shown)
                    .password(true)
                    .id(field_id())
                    .interactive(false),
            )
        }
    }
}

/// Draws the dialog into `ui` and returns the messages of this frame, in the order the user's
/// input made them (at most one `Connect` and one `Cancel`).
pub fn draw(ui: &mut Ui, view: &PromptView, secret: Option<Secret<'_>>) -> Vec<PromptMsg> {
    let enter = take_plain(ui, Key::Enter);
    let escape = take_plain(ui, Key::Escape);
    let mut out = Vec::new();
    egui::CentralPanel::default().show(ui, |ui| {
        if view.failed {
            ui.label(RichText::new(FAILED_TEXT).color(ui.visuals().error_fg_color));
        }
        ui.label(&view.body);
        let r = field(ui, secret);
        ui.ctx()
            .accesskit_node_builder(r.id, |b| b.set_label("Password"));
        let shown = ui.ctx().data(|d| d.get_temp::<u64>(focus_key()));
        if view.field && shown != Some(view.focus) {
            r.request_focus();
            ui.ctx()
                .data_mut(|d| d.insert_temp(focus_key(), view.focus));
        }
        if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), field_id()) {
            state.clear_undoer();
            state.store(ui.ctx(), field_id());
        }
        if let Some(error) = view.error {
            ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
        }
        let mut remember = view.remember;
        if ui
            .add_enabled(
                view.remember_enabled,
                egui::Checkbox::new(&mut remember, "Remember password"),
            )
            .changed()
        {
            out.push(PromptMsg::SetRemember(remember));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(view.connect, Button::new("Connect"))
                .clicked()
            {
                out.push(PromptMsg::Connect);
            }
            if ui.add_enabled(view.cancel, Button::new("Cancel")).clicked() {
                out.push(PromptMsg::Cancel);
            }
        });
    });
    if view.field {
        if enter && !out.contains(&PromptMsg::Connect) {
            out.push(PromptMsg::Connect);
        }
        if escape && !out.contains(&PromptMsg::Cancel) {
            out.push(PromptMsg::Cancel);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use egui::accesskit::{Action, ActionData, ActionRequest, Role};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use ocui_core::ipc::{ExitReason, TunnelState};
    use ocui_core::password_prompt::{Cause, PromptState};
    use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput};

    use super::*;

    const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
    const PW: &str = "PLANTED-pw-012";

    fn work() -> Profile {
        let fields = ProfileFields::parse(&ProfileInput {
            name: "Work".into(),
            server_url: "vpn.example.com".into(),
            username: "alice".into(),
            ..ProfileInput::default()
        })
        .unwrap();
        Profile::new(ProfileId::parse(P1).unwrap(), fields)
    }

    struct Dlg {
        state: PromptState,
        sent: Vec<PromptMsg>,
    }

    fn opened() -> Dlg {
        let mut state = PromptState::new();
        let _ = state.open(&work(), Cause::NoPassword);
        Dlg {
            state,
            sent: Vec::new(),
        }
    }

    fn harness(dlg: Dlg) -> Harness<'static, Dlg> {
        let mut h = Harness::builder()
            .with_size(egui::vec2(SIZE[0], SIZE[1]))
            // Task 045: the theme and type scale, as `tray` installs them.
            .with_context_setup(crate::ui::theme::install)
            .build_ui_state(
                |ui, d: &mut Dlg| {
                    let Some(view) = d.state.view() else {
                        return;
                    };
                    for m in draw(ui, &view, d.state.edit()) {
                        d.sent.push(m);
                        let _ = d.state.update(m);
                    }
                },
                dlg,
            );
        h.run();
        h
    }

    fn typed(h: &mut Harness<'_, Dlg>, text: &str) {
        let node = h.get_by_label("Password");
        node.focus();
        node.type_text(text);
        h.run();
    }

    fn focused_label(h: &Harness<'_, Dlg>) -> Option<String> {
        h.root()
            .children_recursive()
            .find(|n| n.accesskit_node().is_focused())
            .and_then(|n| n.accesskit_node().label())
    }

    /// T32 (§4c, §13 line 9): labels and roles; focus starts in the field.
    #[test]
    fn labels_and_focus() {
        let h = harness(opened());
        assert_eq!(
            h.get_by_label("Password").accesskit_node().role(),
            Role::PasswordInput
        );
        assert_eq!(
            h.get_by_label("Remember password").accesskit_node().role(),
            Role::CheckBox
        );
        for b in ["Connect", "Cancel"] {
            assert_eq!(
                h.get_by_label(b).accesskit_node().role(),
                Role::Button,
                "{b}"
            );
        }
        assert_eq!(focused_label(&h).as_deref(), Some("Password"));
        assert!(h.query_by_label_contains("Password for alice").is_some());
    }

    /// Which control has focus when a key is pressed (T33).
    #[derive(Debug, Clone, Copy)]
    enum Focus {
        Field,
        Checkbox,
        Connect,
        Cancel,
        Nothing,
    }

    fn focus(h: &mut Harness<'_, Dlg>, f: Focus) {
        match f {
            Focus::Field => h.get_by_label("Password").focus(),
            Focus::Checkbox => h.get_by_label("Remember password").focus(),
            Focus::Connect => h.get_by_label("Connect").focus(),
            Focus::Cancel => h.get_by_label("Cancel").focus(),
            Focus::Nothing => {
                h.ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
            }
        }
        h.run();
    }

    fn press(h: &mut Harness<'_, Dlg>, key: Key, modifiers: Modifiers) {
        h.event(Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        h.event(Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers,
        });
        h.run();
    }

    /// A dialog with a typed password, the input log cleared.
    fn ready() -> Harness<'static, Dlg> {
        let mut h = harness(opened());
        typed(&mut h, PW);
        h.state_mut().sent.clear();
        h
    }

    /// T33 (§4c keys, D13, F3): Return → one `Connect` and Escape → one `Cancel` whatever has
    /// focus; Space keeps the focused control's own action; a modified Return is not taken.
    #[test]
    fn keys_per_focus() {
        // Connect is disabled while the field is empty.
        let h = harness(opened());
        assert!(h.get_by_label("Connect").accesskit_node().is_disabled());
        let h = ready();
        assert!(!h.get_by_label("Connect").accesskit_node().is_disabled());
        let all = [
            Focus::Field,
            Focus::Checkbox,
            Focus::Connect,
            Focus::Cancel,
            Focus::Nothing,
        ];
        for f in all {
            let mut h = ready();
            focus(&mut h, f);
            h.state_mut().sent.clear();
            press(&mut h, Key::Enter, Modifiers::NONE);
            assert_eq!(h.state().sent, [PromptMsg::Connect], "Return on {f:?}");
            assert!(!h.state().state.view().unwrap().remember, "{f:?}");
        }
        for f in all {
            let mut h = ready();
            focus(&mut h, f);
            h.state_mut().sent.clear();
            press(&mut h, Key::Escape, Modifiers::NONE);
            assert_eq!(h.state().sent, [PromptMsg::Cancel], "Escape on {f:?}");
        }
        // Space: the focused control's own action.
        let rows = [
            (Focus::Checkbox, vec![PromptMsg::SetRemember(true)]),
            (Focus::Cancel, vec![PromptMsg::Cancel]),
            (Focus::Connect, vec![PromptMsg::Connect]),
        ];
        for (f, want) in rows {
            let mut h = ready();
            focus(&mut h, f);
            h.state_mut().sent.clear();
            press(&mut h, Key::Space, Modifiers::NONE);
            assert_eq!(h.state().sent, want, "Space on {f:?}");
        }
        // Shift+Return is not taken: at most the focused widget's own action.
        for (f, want) in [
            (Focus::Cancel, vec![PromptMsg::Cancel]),
            (Focus::Nothing, vec![]),
        ] {
            let mut h = ready();
            focus(&mut h, f);
            h.state_mut().sent.clear();
            press(&mut h, Key::Enter, Modifiers::SHIFT);
            assert_eq!(h.state().sent, want, "Shift+Return on {f:?}");
        }
        // Empty field + Return → the inline error, no Connect effect.
        let mut h = harness(opened());
        press(&mut h, Key::Enter, Modifiers::NONE);
        assert_eq!(h.state().sent, [PromptMsg::Connect]);
        assert!(!h.state().state.connecting());
        assert_eq!(h.state().state.view().unwrap().error, Some("Required"));
        // A click and a Return in one frame: one Connect.
        let mut h = ready();
        h.get_by_label("Connect").click();
        h.event(Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        h.run();
        assert_eq!(h.state().sent, [PromptMsg::Connect]);
    }

    /// T34 (§4c in flight, G4): while connecting every control is disabled, keys send nothing
    /// and an AccessKit `SetValue` doesn't change the field.
    #[test]
    fn connecting_disables_controls() {
        let mut h = ready();
        press(&mut h, Key::Enter, Modifiers::NONE);
        assert!(h.state().state.connecting());
        h.run();
        assert!(h.query_by_label_contains("Connecting…").is_some());
        for l in ["Password", "Remember password", "Connect", "Cancel"] {
            assert!(h.get_by_label(l).accesskit_node().is_disabled(), "{l}");
        }
        h.state_mut().sent.clear();
        press(&mut h, Key::Enter, Modifiers::NONE);
        press(&mut h, Key::Escape, Modifiers::NONE);
        assert_eq!(h.state().sent, []);
        let (node, tree) = h.get_by_label("Password").accesskit_node().locate();
        h.event(Event::AccessKitActionRequest(ActionRequest {
            action: Action::SetValue,
            target_tree: tree,
            target_node: node,
            data: Some(ActionData::Value("x".into())),
        }));
        h.run();
        match h.state_mut().state.edit() {
            Some(Secret::Show(b)) => assert!(b.is_empty()),
            _ => panic!("editable while connecting"),
        }
        // Its own AuthFailed reopens it with the field focused again.
        let id = ProfileId::parse(P1).unwrap();
        let _ = h
            .state_mut()
            .state
            .on_state(&TunnelState::Connecting { profile_id: id });
        let _ = h.state_mut().state.on_state(&TunnelState::Exited {
            profile_id: id,
            reason: ExitReason::AuthFailed,
            at: 0,
            was_connected: false,
        });
        h.run();
        h.run();
        assert!(h.query_by_label_contains(FAILED_TEXT).is_some());
        assert_eq!(focused_label(&h).as_deref(), Some("Password"));
    }

    /// T35 (AC8): the typed password is masked in the AccessKit tree; egui keeps no undo copy.
    #[test]
    fn password_masked_undo_cleared() {
        let h = ready();
        for node in h.root().children_recursive() {
            let n = node.accesskit_node();
            for t in [n.label(), n.value(), n.description()]
                .into_iter()
                .flatten()
            {
                assert!(!t.contains(PW), "{t}");
            }
        }
        let state = egui::text_edit::TextEditState::load(&h.ctx, field_id()).unwrap();
        let undoer = state.undoer();
        assert!(!undoer.is_in_flux());
        assert!(!undoer.has_undo(&(egui::text::CCursorRange::default(), String::new())));
    }

    /// T36: every fixed text the dialog can show has glyphs in egui's bundled font (the harness
    /// panics on a missing glyph).
    #[test]
    fn fixed_texts_have_glyphs() {
        use ocui_core::credentials::{CredentialError, PasswordRule};
        use ocui_core::password_prompt::CONNECTING_TEXT;
        use ocui_core::settings_model::text::password_text;
        let mut texts: Vec<String> = vec![FAILED_TEXT.into(), CONNECTING_TEXT.into()];
        for r in [
            PasswordRule::Empty,
            PasswordRule::TooLong,
            PasswordRule::LineBreak,
            PasswordRule::Nul,
        ] {
            texts.push(password_text(r).into());
        }
        for e in [
            CredentialError::Locked,
            CredentialError::AccessDenied,
            CredentialError::Other(1),
        ] {
            texts.push(ocui_core::ui_model::save_note_text(e).into());
        }
        texts.push("Connect to Work".into());
        let mut h = Harness::builder()
            .with_size(egui::vec2(SIZE[0], SIZE[1]))
            .build_ui_state(
                |ui, t: &mut Vec<String>| {
                    for s in t.iter() {
                        ui.label(s);
                    }
                },
                texts.clone(),
            );
        h.run();
        for t in texts {
            assert!(h.query_by_label(&t).is_some(), "{t}");
        }
    }

    /// Task 045 (siblings): at the 15-point type scale every control of the password prompt fits its
    /// window ([`SIZE`]).
    #[test]
    fn prompt_fits_at_body_size() {
        let h = harness(opened());
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(SIZE[0], SIZE[1]));
        let mut controls = 0;
        for n in h.root().children_recursive() {
            let role = n.accesskit_node().role();
            if matches!(
                role,
                egui::accesskit::Role::Button
                    | egui::accesskit::Role::TextInput
                    | egui::accesskit::Role::PasswordInput
                    | egui::accesskit::Role::CheckBox
            ) {
                controls += 1;
                let r = n.rect();
                assert!(
                    window.expand(0.5).contains_rect(r),
                    "{role:?} {:?} at {r:?}",
                    n.accesskit_node().label()
                );
            }
        }
        assert!(controls > 0);
    }
}
