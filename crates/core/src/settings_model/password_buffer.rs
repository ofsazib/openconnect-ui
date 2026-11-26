//! The password field's text: a [`SecretString`] edited in place.

use std::fmt;
use std::ops::Range;

use secrecy::{ExposeSecret, SecretString};

/// The text typed into the password field. Each edit builds the new text in a `String` of
/// exactly its length (so turning it into the secret's `Box<str>` does not reallocate) and drops
/// the old [`SecretString`], which zeroizes it. `Debug` prints `PasswordBuffer([REDACTED])`; it
/// has no `Clone`, `Display` or serde impl.
pub struct PasswordBuffer(SecretString);

impl Default for PasswordBuffer {
    fn default() -> Self {
        Self(SecretString::from(String::new()))
    }
}

/// The byte offset of char `index` in `s` (its length when `index` is at or past the end).
fn byte_at(s: &str, index: usize) -> usize {
    s.char_indices().nth(index).map_or(s.len(), |(b, _)| b)
}

/// `parts` joined into a `String` whose capacity equals its length.
fn exact(parts: &[&str]) -> SecretString {
    let mut out = String::with_capacity(parts.iter().map(|p| p.len()).sum());
    for p in parts {
        out.push_str(p);
    }
    SecretString::from(out)
}

impl PasswordBuffer {
    /// An empty buffer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The text (for the text field and [`crate::credentials::Password::parse`]).
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.expose_secret()
    }

    /// Whether nothing is typed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.as_str().is_empty()
    }

    /// Inserts `text` at char index `at` (the end when past it); returns the chars inserted.
    pub fn insert_text(&mut self, text: &str, at: usize) -> usize {
        let cur = self.as_str();
        let b = byte_at(cur, at);
        let next = exact(&[&cur[..b], text, &cur[b..]]);
        self.0 = next;
        text.chars().count()
    }

    /// Deletes the chars in `range` (clamped to the text).
    pub fn delete_char_range(&mut self, range: Range<usize>) {
        let cur = self.as_str();
        let start = byte_at(cur, range.start);
        let end = byte_at(cur, range.end).max(start);
        let next = exact(&[&cur[..start], &cur[end..]]);
        self.0 = next;
    }

    /// Empties the buffer.
    pub fn clear(&mut self) {
        self.0 = SecretString::from(String::new());
    }

    /// Takes the text out, leaving the buffer empty.
    pub fn take(&mut self) -> SecretString {
        std::mem::replace(&mut self.0, SecretString::from(String::new()))
    }
}

impl fmt::Debug for PasswordBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PasswordBuffer([REDACTED])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T20: edits by char index, clear, take, redacted `Debug`.
    #[test]
    fn password_buffer_edits() {
        let mut b = PasswordBuffer::new();
        assert!(b.is_empty());
        assert_eq!(b.insert_text("aé", 0), 2);
        assert_eq!(b.insert_text("ü", 1), 1);
        assert_eq!(b.as_str(), "aüé");
        assert_eq!(b.insert_text("z", 99), 1);
        assert_eq!(b.as_str(), "aüéz");
        b.delete_char_range(1..3);
        assert_eq!(b.as_str(), "az");
        b.delete_char_range(1..99);
        assert_eq!(b.as_str(), "a");
        let (from, to) = (3, 1);
        b.delete_char_range(from..to);
        assert_eq!(b.as_str(), "a");
        b.insert_text("PLANTED-pw-011", 1);
        for text in [format!("{b:?}"), format!("{b:#?}")] {
            assert_eq!(text, "PasswordBuffer([REDACTED])");
        }
        let taken = b.take();
        assert_eq!(taken.expose_secret(), "aPLANTED-pw-011");
        assert!(b.is_empty());
        b.insert_text("x", 0);
        b.clear();
        assert!(b.is_empty());
    }
}
