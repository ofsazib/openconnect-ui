//! The one-time code dialog's egui view (task 018): draws an [`OtpView`] and the field the state
//! hands over ([`Secret`]), and returns the messages the user's input made.
//!
//! Keys (the password prompt's rule, task 012): at the start of each frame, before any widget
//! runs, the view takes every Return and Escape key press without modifiers out of egui's input.
//! While the dialog waits for the code, such a Return gives exactly one `Connect` and such an
//! Escape exactly one `Cancel`, whatever has focus; while its code is being sent they give
//! nothing.
//!
//! Every control has an AccessKit label: the field `Code` (shown in clear, a one-time value), the
//! hint (`The server asks: "<label>"`, a plain label: egui draws the text as given, with no
//! markup), the countdown, the buttons `Connect` and `Cancel`. The field takes focus once per
//! [`OtpView::focus`] value; its undo history is cleared after each frame.

use egui::{Button, Event, Id, Key, Modifiers, RichText, TextEdit, Ui};
use ocui_core::otp_prompt::{OtpMsg, OtpView};
use ocui_core::settings_model::Secret;

use super::secret_text::SecretText;

/// The window's inner size, in points.
pub const SIZE: [f32; 2] = [380.0, 200.0];

/// The id of the code field.
#[must_use]
pub fn field_id() -> Id {
    Id::unique("otp_prompt_field")
}

fn focus_key() -> Id {
    Id::unique("otp_prompt_focus")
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

fn field(ui: &mut Ui, secret: Option<Secret<'_>>) -> egui::Response {
    match secret {
        Some(Secret::Edit(buffer)) => {
            ui.add(TextEdit::singleline(&mut SecretText(buffer)).id(field_id()))
        }
        Some(Secret::Show(buffer)) => {
            let mut shown = buffer.as_str();
            ui.add_enabled(
                false,
                TextEdit::singleline(&mut shown)
                    .id(field_id())
                    .interactive(false),
            )
        }
        None => {
            let mut shown = "";
            ui.add_enabled(
                false,
                TextEdit::singleline(&mut shown)
                    .id(field_id())
                    .interactive(false),
            )
        }
    }
}

/// Draws the dialog into `ui` and returns the messages of this frame (at most one `Connect` and
/// one `Cancel`).
pub fn draw(ui: &mut Ui, view: &OtpView, secret: Option<Secret<'_>>) -> Vec<OtpMsg> {
    let enter = take_plain(ui, Key::Enter);
    let escape = take_plain(ui, Key::Escape);
    let mut out = Vec::new();
    egui::CentralPanel::default().show(ui, |ui| {
        ui.label(&view.hint);
        let r = field(ui, secret);
        ui.ctx()
            .accesskit_node_builder(r.id, |b| b.set_label("Code"));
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
        ui.label(&view.countdown);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(view.connect, Button::new("Connect"))
                .clicked()
            {
                out.push(OtpMsg::Connect);
            }
            if ui.add_enabled(view.cancel, Button::new("Cancel")).clicked() {
                out.push(OtpMsg::Cancel);
            }
        });
    });
    if view.field {
        if enter && !out.contains(&OtpMsg::Connect) {
            out.push(OtpMsg::Connect);
        }
        if escape && !out.contains(&OtpMsg::Cancel) {
            out.push(OtpMsg::Cancel);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use ocui_core::ipc::OtpLabel;
    use ocui_core::otp_prompt::{OtpEffect, OtpState, rule_text};
    use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput};

    use super::*;

    const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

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
        state: OtpState,
        sent: Vec<OtpMsg>,
        effects: Vec<OtpEffect>,
        t: Instant,
    }

    fn opened() -> Dlg {
        let t = Instant::now();
        let mut state = OtpState::new();
        let _ = state.on_requested(
            ProfileId::parse(P1).unwrap(),
            Some(&work()),
            OtpLabel::from_line(b"Verification code: ").unwrap(),
            t,
        );
        Dlg {
            state,
            sent: Vec::new(),
            effects: Vec::new(),
            t,
        }
    }

    fn harness(dlg: Dlg) -> Harness<'static, Dlg> {
        let mut h = Harness::builder()
            .with_size(egui::vec2(SIZE[0], SIZE[1]))
            // Task 045: the theme and type scale, as `tray` installs them.
            .with_context_setup(crate::ui::theme::install)
            .build_ui_state(
                |ui, d: &mut Dlg| {
                    let Some(view) = d.state.view(d.t) else {
                        return;
                    };
                    for m in draw(ui, &view, d.state.edit()) {
                        d.sent.push(m);
                        let fx = d.state.update(m);
                        d.effects.extend(fx);
                    }
                },
                dlg,
            );
        h.run();
        h
    }

    fn focused_label(h: &Harness<'_, Dlg>) -> Option<String> {
        h.root()
            .children_recursive()
            .find(|n| n.accesskit_node().is_focused())
            .and_then(|n| n.accesskit_node().label())
    }

    fn press(h: &mut Harness<'_, Dlg>, key: Key) {
        for pressed in [true, false] {
            h.event(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
        h.run();
    }

    fn typed() -> Harness<'static, Dlg> {
        let mut h = harness(opened());
        let node = h.get_by_label("Code");
        node.focus();
        node.type_text("123456");
        h.run();
        h.state_mut().sent.clear();
        h
    }

    /// T77 (§4c a11y, keys): labels and roles; the field is not a password field; focus starts
    /// in it; Return → one `Connect`, Escape → one `Cancel`; nothing while sending.
    #[test]
    fn labels_focus_keys() {
        let h = harness(opened());
        assert_eq!(
            h.get_by_label("Code").accesskit_node().role(),
            Role::TextInput
        );
        for b in ["Connect", "Cancel"] {
            assert_eq!(h.get_by_label(b).accesskit_node().role(), Role::Button);
        }
        assert!(
            h.query_by_label_contains("The server asks: \"Verification code: \"")
                .is_some()
        );
        assert!(h.query_by_label_contains("60 s left").is_some());
        assert_eq!(focused_label(&h).as_deref(), Some("Code"));
        assert!(h.get_by_label("Connect").accesskit_node().is_disabled());

        let mut h = typed();
        press(&mut h, Key::Enter);
        assert_eq!(h.state().sent, [OtpMsg::Connect]);
        assert!(matches!(
            h.state().effects.as_slice(),
            [OtpEffect::Send { .. }]
        ));
        // Sending: keys give nothing.
        h.state_mut().sent.clear();
        press(&mut h, Key::Enter);
        press(&mut h, Key::Escape);
        assert_eq!(h.state().sent, []);

        let mut h = typed();
        press(&mut h, Key::Escape);
        assert_eq!(h.state().sent, [OtpMsg::Cancel]);
        assert!(matches!(
            h.state().effects.as_slice(),
            [OtpEffect::Close, OtpEffect::Cancel { .. }]
        ));
    }

    /// T79: every fixed text the dialog can show has glyphs in egui's bundled font.
    #[test]
    fn fixed_texts_have_glyphs() {
        use ocui_core::ipc::OtpRule;
        let mut texts: Vec<String> = vec![
            "Code for Work".into(),
            "Code for unknown Profile".into(),
            "The server asks: \"Verification code: \"".into(),
            "60 s left".into(),
            "0 s left".into(),
        ];
        for r in [OtpRule::Empty, OtpRule::TooLong, OtpRule::NotAllowed] {
            texts.push(rule_text(r).into());
        }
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

    /// Task 045 (siblings): at the 15-point type scale every control of the code dialog fits its
    /// window ([`SIZE`]).
    #[test]
    fn otp_fits_at_body_size() {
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
