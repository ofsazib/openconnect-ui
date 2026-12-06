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
//! `'quit'`): the `kAEQuitReason` (`'why?'`) code, read from the event's attribute, else its
//! parameter, and only from a `typeType` or `typeEnumerated` descriptor, goes through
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

/// `typeType`: a four-char code descriptor.
const TYPE_TYPE: u32 = u32::from_be_bytes(*b"type");
/// `typeEnumerated`: an enumerated four-char code descriptor.
const TYPE_ENUMERATED: u32 = u32::from_be_bytes(*b"enum");

/// The reason code of a quit event: the `'why?'` attribute's code, else the `'why?'`
/// parameter's (the first of the two that is a `typeType` or `typeEnumerated` descriptor), else
/// `None`.
fn quit_reason(event: &AnyObject) -> Option<u32> {
    type Desc = Option<Retained<AnyObject>>;
    let key = QUIT_REASON_KEY;
    // SAFETY: `attributeDescriptorForKeyword:` takes an `AEKeyword` (`UInt32`) and returns an
    // autoreleased `NSAppleEventDescriptor` or nil; `event` is the descriptor the manager passed.
    // Reviewed per ADR 0018; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let attr: Desc = unsafe { msg_send![event, attributeDescriptorForKeyword: key] };
    if let Some(code) = attr.as_deref().and_then(reason_code) {
        return Some(code);
    }
    // SAFETY: `paramDescriptorForKeyword:` takes an `AEKeyword` (`UInt32`) and returns an
    // autoreleased `NSAppleEventDescriptor` or nil; `event` is the descriptor the manager passed.
    // Reviewed per ADR 0018; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let param: Desc = unsafe { msg_send![event, paramDescriptorForKeyword: key] };
    param.as_deref().and_then(reason_code)
}

/// The four-char code of a `typeType` or `typeEnumerated` descriptor; `None` for any other type
/// (closed list: the default branch refuses).
fn reason_code(desc: &AnyObject) -> Option<u32> {
    // SAFETY: `descriptorType` returns the descriptor's `DescType` (`UInt32`); `desc` is alive.
    // Reviewed per ADR 0018; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let kind: u32 = unsafe { msg_send![desc, descriptorType] };
    match kind {
        TYPE_TYPE => {
            // SAFETY: `typeCodeValue` returns the `OSType` (`UInt32`) of a `typeType`
            // descriptor; `desc` is alive.
            // Reviewed per ADR 0018; the SAFETY comment above holds.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let code: u32 = unsafe { msg_send![desc, typeCodeValue] };
            Some(code)
        }
        TYPE_ENUMERATED => {
            // SAFETY: `enumCodeValue` returns the `OSType` (`UInt32`) of a `typeEnumerated`
            // descriptor; `desc` is alive.
            // Reviewed per ADR 0018; the SAFETY comment above holds.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let code: u32 = unsafe { msg_send![desc, enumCodeValue] };
            Some(code)
        }
        _ => None,
    }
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

    /// Where the test puts the `'why?'` descriptor of a built quit event.
    #[derive(Clone, Copy, Debug)]
    enum Slot {
        Attribute,
        Parameter,
    }

    /// The kind of `'why?'` descriptor a test builds.
    #[derive(Clone, Copy, Debug)]
    enum Shape {
        TypeCode(u32),
        EnumCode(u32),
        /// A `typeSInt32` descriptor: a type outside the closed list.
        Int32(i32),
        /// A `typeUTF8Text`/`utxt` descriptor holding the text of a reason code.
        Text(&'static str),
    }

    fn class(name: &std::ffi::CStr) -> &'static AnyClass {
        AnyClass::get(name).expect("Foundation class")
    }

    /// A real `NSAppleEventDescriptor` of the given shape.
    fn descriptor(shape: Shape) -> Retained<AnyObject> {
        let cls = class(c"NSAppleEventDescriptor");
        // SAFETY: the class factory methods of `NSAppleEventDescriptor`; each returns a non-nil
        // autoreleased descriptor for these argument types.
        // Reviewed per ADR 0018; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let desc: Option<Retained<AnyObject>> = unsafe {
            match shape {
                Shape::TypeCode(c) => msg_send![cls, descriptorWithTypeCode: c],
                Shape::EnumCode(c) => msg_send![cls, descriptorWithEnumCode: c],
                Shape::Int32(v) => msg_send![cls, descriptorWithInt32: v],
                Shape::Text(t) => {
                    let text = NSString::from_str(t);
                    msg_send![cls, descriptorWithString: &*text]
                }
            }
        };
        desc.expect("descriptor")
    }

    /// A real `'aevt'/'quit'` Apple event with each `(slot, shape)` set under `'why?'`.
    fn quit_event(reasons: &[(Slot, Shape)]) -> Retained<AnyObject> {
        let cls = class(c"NSAppleEventDescriptor");
        let return_id: i16 = -1; // kAutoGenerateReturnID
        let transaction_id: i32 = 0; // kAnyTransactionID
        let none: Option<&AnyObject> = None;
        // SAFETY: `appleEventWithEventClass:eventID:targetDescriptor:returnID:transactionID:`
        // takes two `UInt32` codes, a nullable descriptor, an `SInt16` and an `SInt32`.
        // Reviewed per ADR 0018; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let event: Option<Retained<AnyObject>> = unsafe {
            msg_send![cls, appleEventWithEventClass: QUIT_EVENT_CLASS, eventID: QUIT_EVENT_ID, targetDescriptor: none, returnID: return_id, transactionID: transaction_id]
        };
        let event = event.expect("apple event");
        for &(slot, shape) in reasons {
            let desc = descriptor(shape);
            let key = QUIT_REASON_KEY;
            // SAFETY: both setters take a descriptor and an `AEKeyword` (`UInt32`).
            // Reviewed per ADR 0018; the SAFETY comment above holds.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                match slot {
                    Slot::Attribute => {
                        let () =
                            msg_send![&*event, setAttributeDescriptor: &*desc, forKeyword: key];
                    }
                    Slot::Parameter => {
                        let () = msg_send![&*event, setParamDescriptor: &*desc, forKeyword: key];
                    }
                }
            }
        }
        event
    }

    /// One case: the `'why?'` descriptors set, the expected reason and kind.
    type Row = (Vec<(Slot, Shape)>, Option<u32>, ocui_core::dock::QuitKind);

    const fn code(c: [u8; 4]) -> u32 {
        u32::from_be_bytes(c)
    }

    /// F1 (review r1): the `'why?'` reason of a real quit event is read from the attribute or
    /// the parameter, as `typeType` or `typeEnumerated`; any other descriptor type, an unknown
    /// code or no reason is a user quit.
    #[test]
    fn quit_reason_on_real_descriptors() {
        use ocui_core::dock::QuitKind::{System, User};
        let mut rows: Vec<Row> = Vec::new();
        for reason in [b"rlgo", b"shut", b"rest", b"quia"] {
            let c = code(*reason);
            for slot in [Slot::Attribute, Slot::Parameter] {
                rows.push((vec![(slot, Shape::TypeCode(c))], Some(c), System));
                rows.push((vec![(slot, Shape::EnumCode(c))], Some(c), System));
            }
        }
        // Not a system reason: the code is read, the kind is User.
        for reason in [b"logo", b"zzzz"] {
            let c = code(*reason);
            for slot in [Slot::Attribute, Slot::Parameter] {
                rows.push((vec![(slot, Shape::TypeCode(c))], Some(c), User));
                rows.push((vec![(slot, Shape::EnumCode(c))], Some(c), User));
            }
        }
        // No reason.
        rows.push((vec![], None, User));
        // Types outside the closed list are refused (default branch), in both slots.
        for slot in [Slot::Attribute, Slot::Parameter] {
            rows.push((
                vec![(slot, Shape::Int32(i32::from_be_bytes(*b"rlgo")))],
                None,
                User,
            ));
            rows.push((vec![(slot, Shape::Text("rlgo"))], None, User));
        }
        // Both present: the attribute wins; a refused attribute falls back to the parameter.
        rows.push((
            vec![
                (Slot::Attribute, Shape::EnumCode(code(*b"rlgo"))),
                (Slot::Parameter, Shape::EnumCode(code(*b"zzzz"))),
            ],
            Some(code(*b"rlgo")),
            System,
        ));
        rows.push((
            vec![
                (Slot::Attribute, Shape::Text("zzzz")),
                (Slot::Parameter, Shape::TypeCode(code(*b"shut"))),
            ],
            Some(code(*b"shut")),
            System,
        ));
        for (shape, reason, kind) in rows {
            let event = quit_event(&shape);
            let got = quit_reason(&event);
            assert_eq!(got, reason, "{shape:?}");
            assert_eq!(quit_kind(got), kind, "{shape:?}");
        }
    }
}
