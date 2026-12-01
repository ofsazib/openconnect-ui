//! The backoff of the Agent's control-socket accept loop (task 036.01): what the loop does after
//! an accept error.
//!
//! The k-th consecutive error (k = 1, 2, …) pauses the loop for
//! `min(`[`ACCEPT_BACKOFF_START`]` · 2^(k-1), `[`ACCEPT_BACKOFF_MAX`]`)`: 10, 20, 40, 80, 160, 320,
//! 640, then 1000 ms for each later error. A run of consecutive errors is one window; a success
//! ends it ([`AcceptBackoff::on_success`]), so the next error pauses 10 ms again.
//!
//! Within one window the first error of each [`AcceptErrorKey`] is marked for logging, up to
//! [`MAX_LOGGED_KINDS`] distinct keys; a later error of a logged key, or of a new key once the
//! window holds that many, is counted and not marked. A window therefore produces at most
//! [`MAX_LOGGED_KINDS`] error lines, plus the one line the caller writes when the window ends.

use std::io;
use std::time::Duration;

/// The pause after the first error of a window.
pub const ACCEPT_BACKOFF_START: Duration = Duration::from_millis(10);

/// The longest pause.
pub const ACCEPT_BACKOFF_MAX: Duration = Duration::from_secs(1);

/// How many distinct error keys one window marks for logging.
pub const MAX_LOGGED_KINDS: usize = 8;

/// What an accept error is logged as (closed list): the OS errno when the error carries one
/// (`EMFILE`, `ENFILE`, `ECONNABORTED`, …), else its [`io::ErrorKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceptErrorKey {
    /// The raw OS error number.
    Os(i32),
    /// The error kind of an error without an OS error number.
    Kind(io::ErrorKind),
}

impl AcceptErrorKey {
    /// The key of `error`.
    #[must_use]
    pub fn of(error: &io::Error) -> Self {
        error
            .raw_os_error()
            .map_or_else(|| Self::Kind(error.kind()), Self::Os)
    }
}

/// What the loop does after one error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcceptPause {
    /// How long to wait before the next accept.
    pub delay: Duration,
    /// `Some(key)` when this error is the window's first of its key and the window has logged
    /// fewer than [`MAX_LOGGED_KINDS`] keys: the caller writes one line for it.
    pub log: Option<AcceptErrorKey>,
}

/// The accept loop's error state (module docs).
#[derive(Debug, Default)]
pub struct AcceptBackoff {
    errors: u32,
    logged: Vec<AcceptErrorKey>,
}

impl AcceptBackoff {
    /// No errors yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one accept error; returns the pause and whether to log it.
    pub fn on_error(&mut self, error: &io::Error) -> AcceptPause {
        let delay = Self::delay(self.errors);
        self.errors = self.errors.saturating_add(1);
        let key = AcceptErrorKey::of(error);
        let log = if self.logged.contains(&key) || self.logged.len() >= MAX_LOGGED_KINDS {
            None
        } else {
            self.logged.push(key);
            Some(key)
        };
        AcceptPause { delay, log }
    }

    /// Records a successful accept: ends the window. Returns the window's error count, or `None`
    /// when no error came before it.
    pub fn on_success(&mut self) -> Option<u32> {
        let errors = std::mem::take(&mut self.errors);
        self.logged.clear();
        (errors > 0).then_some(errors)
    }

    /// The pause after `previous` consecutive errors.
    fn delay(previous: u32) -> Duration {
        // 10 ms · 2^7 = 1280 ms is already above the cap, so shifts past 7 are never needed.
        let shift = previous.min(7);
        ACCEPT_BACKOFF_START
            .saturating_mul(1 << shift)
            .min(ACCEPT_BACKOFF_MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // errno values shared by macOS and Linux.
    const ENFILE: i32 = 23;
    const EMFILE: i32 = 24;

    fn os(n: i32) -> io::Error {
        io::Error::from_raw_os_error(n)
    }

    #[test]
    fn delays_double_from_10ms_to_the_1s_cap() {
        let mut b = AcceptBackoff::new();
        let got: Vec<u64> = (0..10)
            .map(|_| u64::try_from(b.on_error(&os(EMFILE)).delay.as_millis()).unwrap_or(0))
            .collect();
        assert_eq!(got, [10, 20, 40, 80, 160, 320, 640, 1000, 1000, 1000]);
        for _ in 0..90 {
            b.on_error(&os(EMFILE));
        }
        assert_eq!(b.on_error(&os(EMFILE)).delay, ACCEPT_BACKOFF_MAX);
    }

    #[test]
    fn delay_stays_capped_when_the_error_count_saturates() {
        let mut b = AcceptBackoff {
            errors: u32::MAX - 1,
            logged: Vec::new(),
        };
        assert_eq!(b.on_error(&os(EMFILE)).delay, ACCEPT_BACKOFF_MAX);
        assert_eq!(b.on_error(&os(EMFILE)).delay, ACCEPT_BACKOFF_MAX);
        assert_eq!(b.on_success(), Some(u32::MAX));
    }

    #[test]
    fn each_key_logs_once_per_window() {
        let mut b = AcceptBackoff::new();
        assert_eq!(
            b.on_error(&os(EMFILE)).log,
            Some(AcceptErrorKey::Os(EMFILE))
        );
        assert_eq!(b.on_error(&os(EMFILE)).log, None);
        assert_eq!(
            b.on_error(&os(ENFILE)).log,
            Some(AcceptErrorKey::Os(ENFILE))
        );
        assert_eq!(b.on_error(&os(ENFILE)).log, None);
        let other = io::Error::other("x");
        assert_eq!(
            b.on_error(&other).log,
            Some(AcceptErrorKey::Kind(io::ErrorKind::Other))
        );
        assert_eq!(b.on_error(&other).log, None);
    }

    #[test]
    fn at_most_eight_keys_are_logged_per_window() {
        let mut b = AcceptBackoff::new();
        for n in 1..=8 {
            assert_eq!(
                b.on_error(&os(n)).log,
                Some(AcceptErrorKey::Os(n)),
                "key {n}"
            );
        }
        assert_eq!(b.on_error(&os(9)).log, None, "the ninth key");
        assert_eq!(b.on_success(), Some(9));
        assert_eq!(b.on_error(&os(9)).log, Some(AcceptErrorKey::Os(9)));
    }

    #[test]
    fn success_resets_delay_and_logged_keys() {
        let mut b = AcceptBackoff::new();
        assert_eq!(b.on_success(), None, "no window without errors");
        for _ in 0..3 {
            b.on_error(&os(EMFILE));
        }
        assert_eq!(b.on_success(), Some(3));
        assert_eq!(b.on_success(), None);
        let p = b.on_error(&os(EMFILE));
        assert_eq!(p.delay, ACCEPT_BACKOFF_START);
        assert_eq!(p.log, Some(AcceptErrorKey::Os(EMFILE)));
    }
}
