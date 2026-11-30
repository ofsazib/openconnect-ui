//! The sleep/wake adapter (task 014): `NSWorkspace` notifications through
//! `objc2-foundation`'s block observer.
//!
//! One of the four modules of the workspace that allow `unsafe` (ADR 0007; the others are
//! `login_item`, ADR 0006, `ifstats`, ADR 0009, and `wifi`, ADR 0010): `addObserverForName:object:queue:usingBlock:` and `removeObserver:`
//! are `unsafe fn` in objc2-foundation 0.3.2, and the notification names are extern statics.
//! Each `unsafe` block makes one such call or read.
//!
//! The observers use queue `nil`, so each block runs on the thread that posts the notification
//! (`NSWorkspace` posts on the main thread). A block only calls [`SystemSink::send`], which puts
//! one message on the driver's unbounded channel and returns: the main thread never waits for
//! the `Suspend` reply (the driver's `suspend_task` does, on the runtime).

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNotificationName};

use crate::runtime::system::{MonitorError, MonitorGuard, SystemEvent, SystemMonitor, SystemSink};

/// The `NSWorkspace` sleep/wake monitor.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacPowerMonitor;

/// The registered observers; dropping it removes them.
struct PowerGuard {
    center: Retained<NSNotificationCenter>,
    tokens: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl MonitorGuard for PowerGuard {}

#[allow(
    unsafe_code,
    reason = "the notification names are extern statics in objc2-app-kit 0.3.2 (ADR 0007)"
)]
fn names() -> [(&'static NSNotificationName, SystemEvent); 2] {
    // SAFETY: reads two immutable `NSString` constants AppKit exports; they are initialised
    // before `main` (the binary links AppKit) and never written.
    // Reviewed per ADR 0007; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let (will_sleep, did_wake) = unsafe {
        (
            NSWorkspaceWillSleepNotification,
            NSWorkspaceDidWakeNotification,
        )
    };
    [
        (will_sleep, SystemEvent::WillSleep),
        (did_wake, SystemEvent::DidWake),
    ]
}

#[allow(
    unsafe_code,
    reason = "the block observer has no safe binding in objc2-foundation 0.3.2 (ADR 0007)"
)]
fn observe(
    center: &NSNotificationCenter,
    name: &NSNotificationName,
    sink: SystemSink,
    event: SystemEvent,
) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        let _ = sink.send(event.clone());
    });
    // SAFETY: `object` is `None` (no type requirement); queue `None` runs the block on the
    // posting thread, which the block allows: it captures only `SystemSink` (an unbounded
    // `tokio` sender, `Send + Sync`) and an owned event, so it is sendable; the center copies
    // the block and keeps it until `removeObserver:` with the returned token.
    // Reviewed per ADR 0007; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) }
}

impl SystemMonitor for MacPowerMonitor {
    fn start(&self, sink: SystemSink) -> Result<Box<dyn MonitorGuard>, MonitorError> {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let tokens = names()
            .into_iter()
            .map(|(name, event)| observe(&center, name, sink.clone(), event))
            .collect();
        Ok(Box::new(PowerGuard { center, tokens }))
    }

    fn name(&self) -> &'static str {
        "power"
    }
}

impl Drop for PowerGuard {
    #[allow(
        unsafe_code,
        reason = "removeObserver: has no safe binding in objc2-foundation 0.3.2 (ADR 0007)"
    )]
    fn drop(&mut self) {
        for token in &self.tokens {
            let observer: &AnyObject = token.as_ref();
            // SAFETY: `observer` is a token this center returned from
            // `addObserverForName:…usingBlock:` and is still retained by `self.tokens`.
            // Reviewed per ADR 0007; the SAFETY comment above holds.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe { self.center.removeObserver(observer) };
        }
    }
}

#[cfg(test)]
mod tests {
    use objc2_foundation::NSString;

    use super::*;
    use crate::runtime::reconnect::DriverMsg;

    /// Posts `name` on the `NSWorkspace` center from this thread.
    #[allow(
        unsafe_code,
        reason = "postNotificationName:object: has no safe binding in objc2-foundation 0.3.2 (ADR 0007)"
    )]
    fn post(name: &str) {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let name = NSString::from_str(name);
        // SAFETY: `object` is `None` (no type requirement); `name` is a valid `NSString`.
        // Reviewed per ADR 0007; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { center.postNotificationName_object(&name, None) };
    }

    /// T-G2 (OS event): the observers forward will-sleep and did-wake in order (which also shows
    /// the extern statics equal these names); after the guard drops, a post delivers nothing.
    #[test]
    fn observer_forwards_will_sleep_and_did_wake() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let guard = MacPowerMonitor.start(SystemSink::new(tx)).unwrap();
        post("NSWorkspaceWillSleepNotification");
        post("NSWorkspaceDidWakeNotification");
        post("NSWorkspaceScreensDidWakeNotification");
        assert_eq!(rx.try_recv().unwrap(), DriverMsg::WillSleep);
        assert_eq!(rx.try_recv().unwrap(), DriverMsg::DidWake);
        assert!(rx.try_recv().is_err());
        drop(guard);
        post("NSWorkspaceWillSleepNotification");
        assert!(rx.try_recv().is_err());
    }
}
