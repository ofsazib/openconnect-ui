//! The reopen Apple event (task 037, ADR 0016): when the app already runs, a double-click,
//! `open -a`, the Dock or Spotlight starts no second process; `LaunchServices` sends
//! `kAEReopenApplication` (`'aevt'` / `'rapp'`) to the running Agent, and winit 0.30 has no hook
//! for it.
//!
//! [`install`] registers one `NSAppleEventManager` handler for that event class and id only; its
//! method calls [`crate::ui::tray::reopen_forwarded`], which sends `UiMsg::Reopen` and returns
//! (the tray turns it into `Activate(Menu)`, or `Activate(Settings)` while the Dock icon shows;
//! task 046). Dropping the [`ReopenGuard`] removes the handler. Every other Apple event keeps
//! `AppKit`'s handling.
//!
//! One of the modules of the Agent that allow `unsafe` (ADR 0016; the others are `login_item`,
//! `power`, `ifstats`, `wifi` and `xpc`): the handler class is declared with `define_class!`, and
//! `setEventHandler:andSelector:forEventClass:andEventID:` (an `unsafe fn` in
//! objc2-foundation 0.3.2, behind a feature that would add the objc2-core-services crate) and
//! `removeEventHandlerForEventClass:andEventID:` are sent with `msg_send!`. Each `unsafe` block
//! makes one call.

#![allow(
    unsafe_code,
    reason = "the reopen Apple event handler class and its registration (ADR 0016)"
)]

use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{AnyThread as _, DefinedClass as _, MainThreadMarker, define_class, msg_send, sel};
use objc2_foundation::NSAppleEventManager;

use crate::runtime::UiSink;

/// `kCoreEventClass`.
pub const REOPEN_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");

/// `kAEReopenApplication`.
pub const REOPEN_EVENT_ID: u32 = u32::from_be_bytes(*b"rapp");

/// What the handler holds: where the reopen goes.
struct Ivars {
    sink: Arc<dyn UiSink>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the class has no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "OcuiReopenHandler"]
    #[ivars = Ivars]
    struct ReopenHandler;

    // SAFETY: `NSObjectProtocol` adds no method here; `NSObject` already implements it.
    unsafe impl NSObjectProtocol for ReopenHandler {}

    impl ReopenHandler {
        // SAFETY: the selector and signature match what `NSAppleEventManager` sends to a
        // handler: `- (void)handleEvent:(NSAppleEventDescriptor *)event
        // withReplyEvent:(NSAppleEventDescriptor *)reply`; both objects are only borrowed.
        #[unsafe(method(handleReopen:withReplyEvent:))]
        fn handle_reopen(&self, _event: &AnyObject, _reply: &AnyObject) {
            crate::ui::tray::reopen_forwarded(&*self.ivars().sink);
        }
    }
);

impl ReopenHandler {
    fn new(sink: Arc<dyn UiSink>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { sink });
        // SAFETY: `NSObject`'s `init` on a freshly allocated object with its ivars set.
        // Reviewed per ADR 0016; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { msg_send![super(this), init] }
    }
}

/// The registered handler; dropping it removes the registration.
pub struct ReopenGuard {
    manager: Retained<NSAppleEventManager>,
    _handler: Retained<ReopenHandler>,
}

impl Drop for ReopenGuard {
    fn drop(&mut self) {
        let manager = &*self.manager;
        // SAFETY: `removeEventHandlerForEventClass:andEventID:` takes two `AEEventClass` /
        // `AEEventID` (`UInt32`) values; the shared manager is alive.
        // Reviewed per ADR 0016; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let () = msg_send![manager, removeEventHandlerForEventClass: REOPEN_EVENT_CLASS, andEventID: REOPEN_EVENT_ID];
        }
    }
}

/// Registers the reopen handler, which sends to `sink` (module docs). Main thread only (the
/// marker): Apple events are delivered there.
#[must_use]
pub fn install(_mtm: MainThreadMarker, sink: Arc<dyn UiSink>) -> ReopenGuard {
    let handler = ReopenHandler::new(sink);
    let manager = NSAppleEventManager::sharedAppleEventManager();
    let target: &AnyObject = &handler;
    let m = &*manager;
    // SAFETY: `handler` is an object of the class above, which implements the selector with the
    // signature the manager calls; the guard keeps it alive until the registration is removed
    // in `Drop`. The class and id are `UInt32` four-char codes.
    // Reviewed per ADR 0016; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        let () = msg_send![m, setEventHandler: target, andSelector: sel!(handleReopen:withReplyEvent:), forEventClass: REOPEN_EVENT_CLASS, andEventID: REOPEN_EVENT_ID];
    }
    ReopenGuard {
        manager,
        _handler: handler,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-F1b: the handler is registered for `'aevt'` / `'rapp'` only.
    #[test]
    fn event_codes_are_aevt_rapp() {
        assert_eq!(REOPEN_EVENT_CLASS, 0x6165_7674);
        assert_eq!(REOPEN_EVENT_ID, 0x7261_7070);
    }
}
