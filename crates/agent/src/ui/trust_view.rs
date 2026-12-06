//! The trust window's egui view (task 013): draws a [`TrustView`] and returns the messages the
//! user's input made.
//!
//! Keys: at the start of each frame, before any widget runs, [`take_default_keys`] removes every
//! key event whose key is Return (`Key::Enter`) or Escape from the frame's input, whatever its
//! modifiers (none, Shift, Alt, Ctrl, Command, any mix), pressed or released, repeated or not, and
//! one such press sends `Cancel` (the default). The match is on the key only, so no modifier set
//! is left for egui's keyboard press of a focused button (which fires on any Return press): a
//! focused `Trust and Connect` / `Trust New Key` button is pressed only by a click, Space, or an
//! accessibility press action. The pins are shown in single-line text fields over a `&str` (an immutable buffer:
//! selectable and copyable, not editable), in the monospace font, each labelled through
//! `labelled_by` (`Server fingerprint`, `Pinned key`, `Presented key`). The checkbox and the
//! buttons are labelled by their text; `Trust New Key` is enabled only while the checkbox is ticked.

use egui::{Button, Event, InputState, Key, RichText, TextEdit, TextStyle, Ui};
use ocui_core::trust_model::{CANCEL_BUTTON, TrustMsg, TrustView};

/// The window's inner size at open, in points.
pub const SIZE: [f32; 2] = [560.0, 280.0];

/// A labelled, read-only, selectable pin field.
fn pin_row(ui: &mut Ui, label: &str, pin: &str) {
    ui.horizontal(|ui| {
        let l = ui.label(label);
        let mut shown = pin;
        ui.add(
            TextEdit::singleline(&mut shown)
                .font(TextStyle::Monospace)
                .desired_width(f32::INFINITY),
        )
        .labelled_by(l.id);
    });
}

/// Removes from `input` every key event of Return or Escape, whatever its modifiers, `pressed`
/// and `repeat` (the match names the key only); `true` when one of them was a press.
pub fn take_default_keys(input: &mut InputState) -> bool {
    let mut pressed = false;
    input.events.retain(|event| match event {
        Event::Key {
            key: Key::Enter | Key::Escape,
            pressed: p,
            ..
        } => {
            pressed |= *p;
            false
        }
        _ => true,
    });
    pressed
}

/// Draws `view` into `ui`; returns the messages of this frame.
pub fn draw(ui: &mut Ui, view: &TrustView) -> Vec<TrustMsg> {
    let mut out = Vec::new();
    if ui.input_mut(take_default_keys) {
        out.push(TrustMsg::Cancel);
    }
    ui.heading(view.title());
    match view {
        TrustView::FirstUse { text, pin } => {
            ui.label(RichText::new(text).strong());
            ui.label(
                "This server's key is not pinned yet. Compare its fingerprint with the one your \
                 administrator gave you before you trust it.",
            );
            pin_row(ui, "Server fingerprint", pin);
        }
        TrustView::Replace {
            text,
            stored,
            presented,
            confirm_label,
            confirmed,
        } => {
            ui.label(RichText::new(text).strong());
            ui.label("The server presented a different key from the pinned one.");
            pin_row(ui, "Pinned key", stored);
            pin_row(ui, "Presented key", presented);
            let mut ticked = *confirmed;
            if ui.checkbox(&mut ticked, confirm_label.as_str()).changed() {
                out.push(TrustMsg::SetConfirmed(ticked));
            }
        }
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let (label, enabled) = view.trust_button();
        if ui.add_enabled(enabled, Button::new(label)).clicked() {
            out.push(view.trust_msg());
        }
        if ui.button(CANCEL_BUTTON).clicked() {
            out.push(TrustMsg::Cancel);
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    use super::*;

    const PIN: &str = "pin-sha256:cHJlc2VudGVkLWJ5LXRoZS1zZXJ2ZXItdDAxMy10c3Q=";
    const STORED: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

    struct S {
        view: TrustView,
        sent: Vec<TrustMsg>,
    }

    fn first_use() -> TrustView {
        TrustView::FirstUse {
            text: "Work · vpn.example.com".into(),
            pin: PIN.into(),
        }
    }

    fn replace(confirmed: bool) -> TrustView {
        TrustView::Replace {
            text: "Work · vpn.example.com".into(),
            stored: STORED.into(),
            presented: PIN.into(),
            confirm_label: "Replace the pinned key for Work".into(),
            confirmed,
        }
    }

    fn harness(view: TrustView) -> Harness<'static, S> {
        let mut h = Harness::builder()
            .with_size(egui::vec2(SIZE[0], SIZE[1]))
            // Task 045: the theme and type scale, as `tray` installs them.
            .with_context_setup(crate::ui::theme::install)
            .build_ui_state(
                |ui, s: &mut S| {
                    let msgs = draw(ui, &s.view);
                    s.sent.extend(msgs);
                },
                S {
                    view,
                    sent: Vec::new(),
                },
            );
        h.run();
        h
    }

    /// T52 (§4c): Return and Escape both send `Cancel`; Tab to the trust button then Return is
    /// still `Cancel`; Space or a click on it trusts.
    #[test]
    fn keys_cancel_and_space_trusts() {
        for key in [Key::Enter, Key::Escape] {
            let mut h = harness(first_use());
            h.key_press(key);
            h.run();
            assert_eq!(h.state().sent, vec![TrustMsg::Cancel], "{key:?}");
        }
        let mut h = harness(first_use());
        h.get_by_label("Trust and Connect").focus();
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().sent, vec![TrustMsg::Cancel]);
        let mut h = harness(first_use());
        h.get_by_label("Trust and Connect").focus();
        h.run();
        h.key_press(Key::Space);
        h.run();
        assert_eq!(h.state().sent, vec![TrustMsg::Trust]);
        let mut h = harness(first_use());
        h.get_by_label("Trust and Connect").click();
        h.run();
        assert_eq!(h.state().sent, vec![TrustMsg::Trust]);
        let mut h = harness(first_use());
        h.get_by_label("Cancel").click();
        h.run();
        assert_eq!(h.state().sent, vec![TrustMsg::Cancel]);
    }

    /// The modifier sets of the F2 table (round 2): each named egui set, the mixes the review
    /// listed, and a set built here that the view's code never names (every flag on).
    fn modifier_sets() -> Vec<(&'static str, egui::Modifiers)> {
        use egui::Modifiers as M;
        vec![
            ("none", M::NONE),
            ("shift", M::SHIFT),
            ("alt", M::ALT),
            ("ctrl", M::CTRL),
            ("command", M::COMMAND),
            ("mac_cmd", M::MAC_CMD | M::COMMAND),
            ("command+shift", M::COMMAND | M::SHIFT),
            ("ctrl+alt+shift", M::CTRL | M::ALT | M::SHIFT),
            (
                "every flag (built here)",
                M {
                    alt: true,
                    ctrl: true,
                    shift: true,
                    mac_cmd: true,
                    command: true,
                },
            ),
        ]
    }

    /// Where the key lands (closed list for the table): the trust button of the first-use view
    /// focused, `Trust New Key` of the ticked replace view focused, or nothing focused.
    fn focus_cases() -> Vec<(&'static str, TrustView, Option<&'static str>)> {
        vec![
            (
                "first use, trust focused",
                first_use(),
                Some("Trust and Connect"),
            ),
            (
                "replace ticked, trust focused",
                replace(true),
                Some("Trust New Key"),
            ),
            ("first use, nothing focused", first_use(), None),
        ]
    }

    /// T52b (round 2, F2): Return and Escape with every modifier set, on every focus case, send
    /// exactly `[Cancel]` and never a trust message; a repeated press does the same; a release
    /// alone sends nothing.
    #[test]
    fn default_keys_cancel_whatever_the_modifiers() {
        for (mname, mods) in modifier_sets() {
            for key in [Key::Enter, Key::Escape] {
                for (fname, view, focus) in focus_cases() {
                    let mut h = harness(view);
                    if let Some(label) = focus {
                        h.get_by_label(label).focus();
                        h.run();
                    }
                    h.key_press_modifiers(mods, key);
                    h.run();
                    assert_eq!(
                        h.state().sent,
                        vec![TrustMsg::Cancel],
                        "{mname} {key:?} {fname}"
                    );
                }
            }
        }
        for (fname, view, focus) in focus_cases() {
            for key in [Key::Enter, Key::Escape] {
                let mut h = harness(view.clone());
                if let Some(label) = focus {
                    h.get_by_label(label).focus();
                    h.run();
                }
                h.event(egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: true,
                    modifiers: egui::Modifiers::COMMAND,
                });
                h.run();
                assert_eq!(
                    h.state().sent,
                    vec![TrustMsg::Cancel],
                    "repeat {key:?} {fname}"
                );
                let mut h = harness(view.clone());
                h.event(egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: false,
                    repeat: false,
                    modifiers: egui::Modifiers::CTRL,
                });
                h.run();
                assert_eq!(h.state().sent, vec![], "release {key:?} {fname}");
            }
        }
    }

    /// T52b (round 2, F2): the filter on a raw input defined here: every Return / Escape event
    /// goes, whatever its fields; Space, Tab, text and pointer events stay.
    #[test]
    fn take_default_keys_keeps_only_other_events() {
        let key = |key, pressed, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        let kept = vec![
            key(Key::Space, true, egui::Modifiers::NONE),
            key(Key::Tab, true, egui::Modifiers::SHIFT),
            egui::Event::Text("\n".into()),
            egui::Event::PointerGone,
        ];
        let mut events = vec![
            key(Key::Enter, true, egui::Modifiers::COMMAND),
            key(Key::Escape, false, egui::Modifiers::CTRL),
        ];
        events.extend(kept.clone());
        let mut input = egui::InputState::default();
        input.events = events;
        assert!(take_default_keys(&mut input));
        assert_eq!(input.events, kept);
        // A release alone is removed but is not a press.
        input.events = vec![key(Key::Enter, false, egui::Modifiers::NONE)];
        assert!(!take_default_keys(&mut input));
        assert_eq!(input.events, vec![]);
    }

    /// T52 (§13 accessibility): labels present; the pin field holds the exact pin and is not
    /// editable (an edit leaves it unchanged).
    #[test]
    fn labels_and_selectable_pin() {
        let mut h = harness(first_use());
        for label in ["Trust and Connect", "Cancel", "Server fingerprint"] {
            assert!(h.query_by_label(label).is_some(), "{label}");
        }
        for node in h.root().children_recursive() {
            let n = node.accesskit_node();
            if [Role::Button, Role::TextInput, Role::CheckBox].contains(&n.role()) {
                assert!(
                    !n.label().unwrap_or_default().trim().is_empty(),
                    "{:?} without a label",
                    n.role()
                );
            }
        }
        let field = h.get_by_label("Server fingerprint");
        assert_eq!(field.accesskit_node().value().as_deref(), Some(PIN));
        field.focus();
        h.run();
        h.get_by_label("Server fingerprint").type_text("x");
        h.run();
        assert_eq!(
            h.get_by_label("Server fingerprint")
                .accesskit_node()
                .value()
                .as_deref(),
            Some(PIN)
        );
        assert_eq!(h.state().sent, vec![]);
    }

    /// T52 (§4c): the replace view shows both pins; `Trust New Key` is disabled until the
    /// checkbox is ticked; the checkbox is labelled.
    #[test]
    fn replace_needs_the_checkbox() {
        let mut h = harness(replace(false));
        for label in ["Pinned key", "Presented key", "Trust New Key", "Cancel"] {
            assert!(h.query_by_label(label).is_some(), "{label}");
        }
        assert_eq!(
            h.get_by_label("Pinned key")
                .accesskit_node()
                .value()
                .as_deref(),
            Some(STORED)
        );
        assert_eq!(
            h.get_by_label("Presented key")
                .accesskit_node()
                .value()
                .as_deref(),
            Some(PIN)
        );
        assert!(
            h.get_by_label("Trust New Key")
                .accesskit_node()
                .is_disabled()
        );
        h.get_by_label("Trust New Key").click();
        h.run();
        assert_eq!(h.state().sent, vec![]);
        h.get_by_label("Replace the pinned key for Work").click();
        h.run();
        assert_eq!(h.state().sent, vec![TrustMsg::SetConfirmed(true)]);
        let mut h = harness(replace(true));
        assert!(
            !h.get_by_label("Trust New Key")
                .accesskit_node()
                .is_disabled()
        );
        h.get_by_label("Trust New Key").click();
        h.run();
        assert_eq!(h.state().sent, vec![TrustMsg::TrustNewKey]);
        let mut h = harness(replace(true));
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().sent, vec![TrustMsg::Cancel]);
    }

    /// Task 045 (siblings): at the 15-point type scale every control of the trust window fits its
    /// window ([`SIZE`]).
    #[test]
    fn trust_fits_at_body_size() {
        let h = harness(first_use());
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
