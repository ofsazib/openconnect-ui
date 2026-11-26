//! The password field's text buffer, shared by the Settings window (task 011) and the password
//! prompt (task 012).

use std::any::TypeId;
use std::ops::Range;

use egui::text::CharIndex;
use ocui_core::settings_model::PasswordBuffer;

/// The password field's text buffer: a [`PasswordBuffer`] seen through egui's `TextBuffer`.
pub struct SecretText<'a>(pub &'a mut PasswordBuffer);

impl egui::TextBuffer for SecretText<'_> {
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        self.0.as_str()
    }
    fn insert_text(&mut self, text: &str, char_index: CharIndex) -> usize {
        self.0.insert_text(text, char_index.0)
    }
    fn delete_char_range(&mut self, char_range: Range<CharIndex>) {
        self.0
            .delete_char_range(char_range.start.0..char_range.end.0);
    }
    fn clear(&mut self) {
        self.0.clear();
    }
    fn replace_with(&mut self, text: &str) {
        self.0.clear();
        self.0.insert_text(text, 0);
    }
    fn type_id(&self) -> TypeId {
        TypeId::of::<PasswordBuffer>()
    }
}
