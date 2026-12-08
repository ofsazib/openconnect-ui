//! The menu-bar UI: the controller over `ocui_core::ui_model`, the template icons, the tray
//! rendered from them, the popover's egui view (task 043), the Settings window's egui view
//! (task 011), the password prompt's (task 012), the one-time code dialog's (task 018), the
//! uninstall confirmation's (task 029.01) and the window theme (task 042; task 045: the
//! redesign canvas).

pub mod controller;
pub mod icon;
pub mod otp_view;
pub mod popover_view;
pub mod prompt_view;
#[cfg(test)]
pub(crate) mod render_tests;
#[cfg(test)]
mod screenshots;
pub mod secret_text;
pub mod settings_view;
pub mod theme;
pub mod tray;
pub mod trust_view;
pub mod uninstall_view;

use std::pin::pin;
use std::task::{Context, Poll, Waker};

/// Polls `fut` once with a no-op waker: its output when it is ready at once, `None` when it is
/// pending (it is then dropped). Never waits.
pub fn poll_ready_once<F: Future>(fut: F) -> Option<F::Output> {
    let mut cx = Context::from_waker(Waker::noop());
    match pin!(fut).poll(&mut cx) {
        Poll::Ready(v) => Some(v),
        Poll::Pending => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T54: a ready future gives its value; a pending one gives `None`.
    #[test]
    fn poll_ready_once_cases() {
        assert_eq!(poll_ready_once(std::future::ready(7)), Some(7));
        assert_eq!(poll_ready_once(std::future::pending::<u8>()), None);
        assert_eq!(poll_ready_once(async { 3 + 4 }), Some(7));
    }
}
