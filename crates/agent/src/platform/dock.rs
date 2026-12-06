//! The Dock menu, the last-window answer and the quit Apple event (task 046, ADR 0018).
//!
//! winit 0.30 has no hook for `applicationDockMenu:` or
//! `applicationShouldTerminateAfterLastWindowClosed:`, and its delegate cannot be replaced
//! (winit downcasts `NSApp.delegate`). [`install`] adds those two methods to the class of
//! `NSApp.delegate` with `class_addMethod`, each only when the class has none (else it logs
//! `dock_method_exists` with the selector and adds nothing); with no delegate it logs
//! `dock_delegate_missing` and adds nothing. `applicationDockMenu:` answers the menu of
//! `ocui_core::dock::DockMenuItem::ALL`, whose items target a handler object that sends
//! [`crate::ui::tray::dock_menu_msg`]; `applicationShouldTerminateAfterLastWindowClosed:` answers
//! NO.
//!
//! It also registers an `NSAppleEventManager` handler for `kAEQuitApplication` (`'aevt'` /
//! `'quit'`): the `kAEQuitReason` (`'why?'`) parameter's enum code goes through
//! `ocui_core::dock::quit_kind` and [`crate::ui::tray::quit_event_action`]: a user quit sends
//! Quit through the popover's Quit path; a system quit (logout, restart, shutdown, quit-all)
//! calls `NSApplication terminate:`, as `AppKit` does by default. Dropping the [`DockGuard`]
//! removes the quit handler and empties the Dock menu (the added methods stay; with no menu
//! `applicationDockMenu:` answers nil).
//!
//! One of the modules of the Agent that allow `unsafe` (ADR 0018); each `unsafe` block makes one
//! call.

#![allow(
    unsafe_code,
    reason = "the Dock menu methods, their handler class and the quit Apple event handler (ADR 0018)"
)]

use std::cell::RefCell;
use std::ffi::CString;
use std::sync::Arc;

use objc2::encode::Encode as _;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, NSObject, NSObjectProtocol, Sel};
use objc2::{
    AnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly as _, define_class,
    msg_send, sel,
};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::{NSAppleEventManager, NSString};
use ocui_core::dock::{DockMenuItem, quit_kind};

use crate::runtime::UiSink;
use crate::ui::tray::{QuitAction, dock_menu_msg, quit_event_action};

/// `kCoreEventClass`.
pub const QUIT_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
/// `kAEQuitApplication`.
pub const QUIT_EVENT_ID: u32 = u32::from_be_bytes(*b"quit");
/// `kAEQuitReason`.
pub const QUIT_REASON_KEY: u32 = u32::from_be_bytes(*b"why?");

thread_local! {
    /// The Dock menu `applicationDockMenu:` answers (main thread only).
    static DOCK_MENU: RefCell<Option<Retained<NSMenu>>> = const { RefCell::new(None) };
}

/// What the handler holds: where its messages go.
struct Ivars {
    sink: Arc<dyn UiSink>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the class has no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "OcuiDockHandler"]
    #[ivars = Ivars]
    struct DockHandler;

    // SAFETY: `NSObjectProtocol` adds no method here; `NSObject` already implements it.
    unsafe impl NSObjectProtocol for DockHandler {}

    impl DockHandler {
        // SAFETY: a menu item's action: `- (void)openApp:(id)sender`; the sender is borrowed.
        #[unsafe(method(openApp:))]
        fn open_app(&self, _sender: Option<&AnyObject>) {
            let _ = self.ivars().sink.send(dock_menu_msg(DockMenuItem::Open));
        }

        // SAFETY: a menu item's action: `- (void)quitApp:(id)sender`; the sender is borrowed.
        #[unsafe(method(quitApp:))]
        fn quit_app(&self, _sender: Option<&AnyObject>) {
            let _ = self.ivars().sink.send(dock_menu_msg(DockMenuItem::Quit));
        }

        // SAFETY: the selector and signature match what `NSAppleEventManager` sends to a
        // handler: `- (void)handleEvent:(NSAppleEventDescriptor *)event
        // withReplyEvent:(NSAppleEventDescriptor *)reply`; both objects are only borrowed.
        #[unsafe(method(handleQuit:withReplyEvent:))]
        fn handle_quit(&self, event: &AnyObject, _reply: &AnyObject) {
            match quit_event_action(quit_kind(quit_reason(event))) {
                QuitAction::Send(msg) => {
                    let _ = self.ivars().sink.send(msg);
                }
                QuitAction::Terminate => {
                    tracing::info!(event = "system_quit");
                    if let Some(mtm) = MainThreadMarker::new() {
                        NSApplication::sharedApplication(mtm).terminate(None);
                    }
                }
            }
        }
    }
);

impl DockHandler {
    fn new(sink: Arc<dyn UiSink>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { sink });
        // SAFETY: `NSObject`'s `init` on a freshly allocated object with its ivars set.
        // Reviewed per ADR 0018; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { msg_send![super(this), init] }
    }
}

/// The `'why?'` parameter's enum code of a quit event, when it has one.
fn quit_reason(event: &AnyObject) -> Option<u32> {
    type Desc = Option<Retained<AnyObject>>;
    let key = QUIT_REASON_KEY;
    // SAFETY: `paramDescriptorForKeyword:` takes an `AEKeyword` (`UInt32`) and returns an
    // autoreleased `NSAppleEventDescriptor` or nil; `event` is the descriptor the manager passed.
    // Reviewed per ADR 0018; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let desc: Desc = unsafe { msg_send![event, paramDescriptorForKeyword: key] };
    let desc = desc?;
    // SAFETY: `enumCodeValue` returns the descriptor's `OSType` (`UInt32`); `desc` is alive.
    // Reviewed per ADR 0018; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let code: u32 = unsafe { msg_send![&*desc, enumCodeValue] };
    Some(code)
}

/// `applicationDockMenu:`: the stored menu (+0), or nil.
extern "C-unwind" fn dock_menu_imp(
    _this: *mut AnyObject,
    _cmd: Sel,
    _sender: *mut AnyObject,
) -> *mut NSMenu {
    DOCK_MENU.with(|m| {
        m.borrow().as_ref().map_or(std::ptr::null_mut(), |menu| {
            Retained::as_ptr(menu).cast_mut()
        })
    })
}

/// `applicationShouldTerminateAfterLastWindowClosed:`: NO.
extern "C-unwind" fn no_terminate_imp(
    _this: *mut AnyObject,
    _cmd: Sel,
    _sender: *mut AnyObject,
) -> Bool {
    Bool::NO
}

/// The type encoding `<ret>@:@` of a delegate method taking the sender.
fn encoding(ret: &objc2::encode::Encoding) -> CString {
    let text = format!(
        "{ret}{}{}{}",
        <*mut AnyObject>::ENCODING,
        Sel::ENCODING,
        <*mut AnyObject>::ENCODING
    );
    CString::new(text).unwrap_or_default()
}

/// Adds `imp` as `name` to `cls` unless the class (or a superclass) already has it.
fn add_method(cls: &AnyClass, name: Sel, imp: Imp, types: &CString) {
    if cls.instance_method(name).is_some() {
        tracing::warn!(
            event = "dock_method_exists",
            selector = name.name().to_str().unwrap_or("?")
        );
        return;
    }
    let cls_ptr: *const AnyClass = cls;
    // SAFETY: `cls` is a registered class (the delegate's); `imp` has the C signature of the
    // selector (`self`, `_cmd`, the sender) and `types` is its encoding.
    // Reviewed per ADR 0018; the SAFETY comment above holds.
    let types = types.as_ptr();
    let cls_mut = cls_ptr.cast_mut();
    // SAFETY: as above.
    // Reviewed per ADR 0018; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let added = unsafe { objc2::ffi::class_addMethod(cls_mut, name, imp, types) };
    if !added.as_bool() {
        tracing::warn!(
            event = "dock_method_exists",
            selector = name.name().to_str().unwrap_or("?")
        );
    }
}

/// The Dock menu of `DockMenuItem::ALL`, each item targeting `handler`.
fn build_menu(mtm: MainThreadMarker, handler: &DockHandler) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    for item in DockMenuItem::ALL {
        let action = match item {
            DockMenuItem::Open => sel!(openApp:),
            DockMenuItem::Quit => sel!(quitApp:),
        };
        // SAFETY: `initWithTitle:action:keyEquivalent:` on a fresh item with two strings and a
        // selector the handler implements.
        // Reviewed per ADR 0018; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let entry = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(item.title()),
                Some(action),
                &NSString::from_str(""),
            )
        };
        let target: &AnyObject = handler;
        // SAFETY: the target is weak; the guard keeps the handler alive while the menu is used.
        // Reviewed per ADR 0018; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { entry.setTarget(Some(target)) };
        menu.addItem(&entry);
    }
    menu
}

/// The installed Dock menu and quit handler; dropping it removes the quit handler and empties
/// the Dock menu.
pub struct DockGuard {
    manager: Retained<NSAppleEventManager>,
    _handler: Retained<DockHandler>,
}

impl Drop for DockGuard {
    fn drop(&mut self) {
        DOCK_MENU.with(|m| m.borrow_mut().take());
        let manager = &*self.manager;
        // SAFETY: `removeEventHandlerForEventClass:andEventID:` takes two `UInt32` codes; the
        // shared manager is alive.
        // Reviewed per ADR 0018; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let () = msg_send![manager, removeEventHandlerForEventClass: QUIT_EVENT_CLASS, andEventID: QUIT_EVENT_ID];
        }
    }
}

/// Adds `applicationDockMenu:` and `applicationShouldTerminateAfterLastWindowClosed:` to the
/// delegate's class `cls` (each only when it has none).
fn add_delegate_methods(cls: &AnyClass) {
    let menu_fn: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut NSMenu =
        dock_menu_imp;
    // SAFETY: a function pointer cast to the runtime's untyped `Imp`; the runtime calls it with
    // the signature `types` states.
    // Reviewed per ADR 0018; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let menu_imp: Imp = unsafe { std::mem::transmute(menu_fn) };
    add_method(
        cls,
        sel!(applicationDockMenu:),
        menu_imp,
        &encoding(&<*mut AnyObject>::ENCODING),
    );
    let term_fn: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> Bool =
        no_terminate_imp;
    // SAFETY: as above.
    // Reviewed per ADR 0018; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let term_imp: Imp = unsafe { std::mem::transmute(term_fn) };
    add_method(
        cls,
        sel!(applicationShouldTerminateAfterLastWindowClosed:),
        term_imp,
        &encoding(&Bool::ENCODING),
    );
}

/// Installs the Dock menu, the last-window answer and the quit handler (module docs). Main
/// thread only (the marker): `AppKit` asks the delegate and delivers Apple events there.
#[must_use]
pub fn install(mtm: MainThreadMarker, sink: Arc<dyn UiSink>) -> DockGuard {
    let handler = DockHandler::new(sink);
    let app = NSApplication::sharedApplication(mtm);
    if let Some(delegate) = app.delegate() {
        let obj: &AnyObject = (*delegate).as_ref();
        DOCK_MENU.with(|m| *m.borrow_mut() = Some(build_menu(mtm, &handler)));
        add_delegate_methods(obj.class());
    } else {
        tracing::warn!(event = "dock_delegate_missing");
    }
    let manager = NSAppleEventManager::sharedAppleEventManager();
    let target: &AnyObject = &handler;
    let m = &*manager;
    // SAFETY: `handler` is an object of the class above, which implements the selector with the
    // signature the manager calls; the guard keeps it alive until the registration is removed
    // in `Drop`. The class and id are `UInt32` four-char codes.
    // Reviewed per ADR 0018; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        let () = msg_send![m, setEventHandler: target, andSelector: sel!(handleQuit:withReplyEvent:), forEventClass: QUIT_EVENT_CLASS, andEventID: QUIT_EVENT_ID];
    }
    DockGuard {
        manager,
        _handler: handler,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The quit event's codes: `'aevt'` / `'quit'`, reason key `'why?'`.
    #[test]
    fn quit_event_codes() {
        assert_eq!(QUIT_EVENT_CLASS, 0x6165_7674);
        assert_eq!(QUIT_EVENT_ID, 0x7175_6974);
        assert_eq!(QUIT_REASON_KEY, 0x7768_793f);
    }

    /// The method encodings: an object or a `BOOL` return, then `self`, `_cmd` and the sender.
    #[test]
    fn method_encodings() {
        assert_eq!(
            encoding(&<*mut AnyObject>::ENCODING).to_str().unwrap(),
            "@@:@"
        );
        let b = encoding(&Bool::ENCODING);
        let b = b.to_str().unwrap();
        assert!(b == "B@:@" || b == "c@:@", "{b}");
    }
}
