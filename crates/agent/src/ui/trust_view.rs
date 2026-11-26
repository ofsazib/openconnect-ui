//! The trust window's egui view (task 013): draws a [`TrustView`] and returns the messages the
//! user's input made.
//!
//! Keys: at the start of each frame the view consumes Return and Escape and sends `Cancel` (the
//! default), so a focused `Trust and Connect` / `Trust New Key` button is pressed only by a click
//! or Space. The pins are shown in single-line text fields over a `&str` (an immutable buffer:
//! selectable and copyable, not editable), in the monospace font, each labelled through
//! `labelled_by` (`Server fingerprint`, `Pinned key`, `Presented key`). The checkbox and the
//! buttons are labelled by their text; `Trust New Key` is enabled only while the checkbox is ticked.

use egui::{Button, Key, Modifiers, RichText, TextEdit, TextStyle, Ui};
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

/// Draws `view` into `ui`; returns the messages of this frame.
pub fn draw(ui: &mut Ui, view: &TrustView) -> Vec<TrustMsg> {
    let mut out = Vec::new();
    let (enter, escape) = ui.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    if enter || escape {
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
}
