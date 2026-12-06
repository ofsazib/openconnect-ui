//! The uninstall confirmation's egui view (task 029.01): draws a [`ConfirmView`] and returns
//! the messages the user's input made.
//!
//! Content, in order: the heading, `This removes:` and the three removed lines, the disconnect
//! line, the `ocui` link line, the translocation line (only when `translocated`), the checkbox
//! `Also remove my settings, logs and saved passwords` (AccessKit check box labelled by its
//! text), then `Cancel` and `Uninstall` (the destructive one, its text in the theme's warning
//! colour). Tab order: checkbox → `Cancel` → `Uninstall`.
//!
//! Keys: at the start of each frame, before any widget runs, every Return and Escape key event
//! is taken from the frame's input ([`trust_view::take_default_keys`], the same rule as the
//! trust window), and one such press sends `Cancel` (the default). A focused `Uninstall` is
//! pressed only by a click, Space or an accessibility press action.

use egui::{Button, RichText, Ui};
use ocui_core::uninstall::{ConfirmMsg, ConfirmView, text};

use super::trust_view::take_default_keys;

/// The window's inner size at open, in points.
pub const SIZE: [f32; 2] = [460.0, 300.0];

/// Draws `view` into `ui`; returns the messages of this frame.
pub fn draw(ui: &mut Ui, view: &ConfirmView) -> Vec<ConfirmMsg> {
    let mut out = Vec::new();
    if ui.input_mut(take_default_keys) {
        out.push(ConfirmMsg::Cancel);
    }
    ui.heading(text::TITLE);
    ui.label(text::REMOVES);
    for line in text::REMOVED {
        ui.label(format!("• {line}"));
    }
    ui.label(text::DISCONNECT);
    ui.label(text::OCUI_LINK);
    if view.translocated {
        ui.label(RichText::new(text::TRANSLOCATED).color(ui.visuals().warn_fg_color));
    }
    ui.add_space(8.0);
    let mut ticked = view.remove_data;
    if ui.checkbox(&mut ticked, text::REMOVE_DATA).changed() {
        out.push(ConfirmMsg::ToggleRemoveData);
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button(text::CANCEL).clicked() {
            out.push(ConfirmMsg::Cancel);
        }
        let warn = ui.visuals().warn_fg_color;
        if ui
            .add(Button::new(RichText::new(text::UNINSTALL).color(warn)))
            .clicked()
        {
            out.push(ConfirmMsg::Confirm);
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use egui::Key;
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    use super::*;

    struct S {
        view: ConfirmView,
        sent: Vec<ConfirmMsg>,
    }

    fn harness(translocated: bool) -> Harness<'static, S> {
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
                    view: ConfirmView {
                        remove_data: false,
                        translocated,
                    },
                    sent: Vec::new(),
                },
            );
        h.run();
        h
    }

    fn focused_label(h: &Harness<'_, S>) -> String {
        h.root()
            .children_recursive()
            .find(|n| n.accesskit_node().is_focused())
            .and_then(|n| n.accesskit_node().label())
            .unwrap_or_default()
    }

    /// UV `confirmation_labels_and_keys` (§4c accessibility).
    #[test]
    fn confirmation_labels_and_keys() {
        let h = harness(false);
        let cb = h.get_by_label(text::REMOVE_DATA);
        assert_eq!(cb.accesskit_node().role(), Role::CheckBox);
        assert_eq!(
            cb.accesskit_node().toggled(),
            Some(egui::accesskit::Toggled::False)
        );
        assert_eq!(
            h.get_by_label(text::UNINSTALL).accesskit_node().role(),
            Role::Button
        );
        assert_eq!(
            h.get_by_label(text::CANCEL).accesskit_node().role(),
            Role::Button
        );
        for line in text::REMOVED {
            let _ = h.get_by_label(&format!("• {line}"));
        }
        let _ = h.get_by_label(text::DISCONNECT);
        let _ = h.get_by_label(text::OCUI_LINK);
        for key in [Key::Escape, Key::Enter] {
            let mut h = harness(false);
            h.key_press(key);
            h.run();
            assert_eq!(h.state().sent, [ConfirmMsg::Cancel], "{key:?}");
        }
        // Return on a focused Uninstall is still Cancel; Space presses it.
        let mut h = harness(false);
        h.get_by_label(text::UNINSTALL).focus();
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().sent, [ConfirmMsg::Cancel]);
        let mut h = harness(false);
        h.get_by_label(text::UNINSTALL).focus();
        h.run();
        h.key_press(Key::Space);
        h.run();
        assert_eq!(h.state().sent, [ConfirmMsg::Confirm]);
        let mut h = harness(false);
        h.get_by_label(text::REMOVE_DATA).click();
        h.run();
        assert_eq!(h.state().sent, [ConfirmMsg::ToggleRemoveData]);
        let mut h = harness(false);
        h.get_by_label(text::CANCEL).click();
        h.run();
        assert_eq!(h.state().sent, [ConfirmMsg::Cancel]);
    }

    /// UV: Tab order checkbox → `Cancel` → `Uninstall`.
    #[test]
    fn tab_order() {
        let mut h = harness(false);
        let mut seen = Vec::new();
        for _ in 0..3 {
            h.key_press(Key::Tab);
            h.run();
            seen.push(focused_label(&h));
        }
        assert_eq!(seen, [text::REMOVE_DATA, text::CANCEL, text::UNINSTALL]);
    }

    /// UV `translocated_line_shown_only_when_translocated` (D18).
    #[test]
    fn translocated_line_shown_only_when_translocated() {
        let h = harness(true);
        let _ = h.get_by_label(text::TRANSLOCATED);
        let h = harness(false);
        assert!(h.query_by_label(text::TRANSLOCATED).is_none());
    }

    /// Task 045 (siblings): at the 15-point type scale every control of the uninstall confirmation fits its
    /// window ([`SIZE`]).
    #[test]
    fn uninstall_fits_at_body_size() {
        let h = harness(false);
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
