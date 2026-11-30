//! The press filter (task 024): one accepted press per 500 ms.

use std::time::{Duration, Instant};

/// The shortest time between two accepted presses.
pub const DEBOUNCE: Duration = Duration::from_millis(500);

/// Accepts a press when it comes [`DEBOUNCE`] or more after the last accepted one; a refused
/// press does not move the window.
#[derive(Debug, Clone, Copy, Default)]
pub struct Debounce {
    last: Option<Instant>,
}

impl Debounce {
    /// A filter that accepts the next press.
    #[must_use]
    pub const fn new() -> Self {
        Self { last: None }
    }

    /// Whether a press at `now` is accepted (and, when it is, records it).
    pub fn accept(&mut self, now: Instant) -> bool {
        let ok = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= DEBOUNCE);
        if ok {
            self.last = Some(now);
        }
        ok
    }
}
