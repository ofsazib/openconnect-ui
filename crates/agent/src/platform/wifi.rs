//! The Wi-Fi and Location adapter (task 023): CoreWLAN for the current Wi-Fi name and its change
//! events, CoreLocation for the Location authorization, its request and its change events.
//!
//! One of the four modules of the Agent that allow `unsafe` (ADR 0010; the others are
//! `login_item`, ADR 0006, `power`, ADR 0007, and `ifstats`, ADR 0009): objc2-core-wlan and objc2-core-location 0.3.2
//! expose these methods as `unsafe fn`, and the two delegate classes are declared with
//! `define_class!` and an `unsafe impl` of their protocol. Each `unsafe` block makes one call.
//!
//! - [`MacWifiInfo`] (`WifiInfo`, called on a worker only): the authorization through the class
//!   method `+[CLLocationManager authorizationStatus]` (deprecated since macOS 11; the instance
//!   method would need a manager made on this thread), and, only when the caller wants the name
//!   and the authorization is `Authorized`, `CWWiFiClient.shared().interface()?.ssid()`. Neither
//!   call prompts. The name is never logged.
//! - [`MacWifiMonitor`] (`SystemMonitor`, started on the main thread): a `CLLocationManager`
//!   whose delegate's `locationManagerDidChangeAuthorization:` (on the main run loop) and a
//!   `CWWiFiClient` whose delegate's `ssidDidChangeForWiFiInterfaceWithName:` (on CoreWLAN's own
//!   queue) each only call [`SystemSink::send`] with `SystemEvent::WifiChanged`. Dropping the
//!   guard stops the CoreWLAN monitoring and clears both delegates.
//! - [`MacLocationAccess`] (`LocationAccess`, main thread): `requestWhenInUseAuthorization` on a
//!   manager it keeps, and `open_settings` through `platform::macos`.

#![allow(
    unsafe_code,
    reason = "CoreWLAN / CoreLocation calls and their delegate classes (ADR 0010)"
)]

use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread as _, DefinedClass as _, MainThreadMarker, define_class, msg_send};
use objc2_core_location::{CLLocationManager, CLLocationManagerDelegate};
use objc2_core_wlan::{CWEventDelegate, CWEventType, CWWiFiClient};
use objc2_foundation::NSString;
use ocui_core::trust::{LocationAccess, LocationAuth, Ssid, SsidRead, WifiInfo, WifiReading};

use crate::runtime::system::{MonitorError, MonitorGuard, SystemEvent, SystemMonitor, SystemSink};

/// The authorization now (no prompt).
fn authorization() -> LocationAuth {
    #[allow(
        deprecated,
        reason = "the instance method needs a manager made on this thread"
    )]
    // SAFETY: a class method with no arguments that returns a plain integer; CoreLocation
    // allows it on any thread.
    // Reviewed per ADR 0010; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let raw = unsafe { CLLocationManager::authorizationStatus_class() };
    LocationAuth::from_raw(raw.0)
}

/// The Wi-Fi port over CoreWLAN and CoreLocation.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacWifiInfo;

impl WifiInfo for MacWifiInfo {
    fn read(&self, want_ssid: bool) -> WifiReading {
        let auth = authorization();
        if !(want_ssid && auth.is_authorized()) {
            return WifiReading {
                auth,
                ssid: SsidRead::NotRead,
            };
        }
        // SAFETY: the shared client is a process-wide singleton CoreWLAN documents as usable
        // from any thread.
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let client = unsafe { CWWiFiClient::sharedWiFiClient() };
        // SAFETY: a getter on the live client above; `None` without a Wi-Fi interface.
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let name = unsafe { client.interface() }.and_then(|iface| {
            // SAFETY: a getter on the live interface; `None` when not associated or not allowed.
            // Reviewed per ADR 0010; the SAFETY comment above holds.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe { iface.ssid() }
        });
        WifiReading {
            auth,
            ssid: SsidRead::Read(name.and_then(|n| Ssid::parse(&n.to_string()).ok())),
        }
    }
}

/// What a delegate holds: where its events go.
struct Ivars {
    sink: SystemSink,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the class has no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "OcuiWifiEventDelegate"]
    #[ivars = Ivars]
    struct WifiDelegate;

    // SAFETY: `NSObjectProtocol` adds no method here; `NSObject` already implements it.
    unsafe impl NSObjectProtocol for WifiDelegate {}

    // SAFETY: the one method's selector and signature match `CWEventDelegate`'s
    // `- (void)ssidDidChangeForWiFiInterfaceWithName:(NSString *)interfaceName`.
    unsafe impl CWEventDelegate for WifiDelegate {
        #[unsafe(method(ssidDidChangeForWiFiInterfaceWithName:))]
        fn ssid_did_change(&self, _name: &NSString) {
            let _ = self.ivars().sink.send(SystemEvent::WifiChanged);
        }
    }
);

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the class has no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "OcuiLocationDelegate"]
    #[ivars = Ivars]
    struct LocationDelegate;

    // SAFETY: `NSObjectProtocol` adds no method here; `NSObject` already implements it.
    unsafe impl NSObjectProtocol for LocationDelegate {}

    // SAFETY: the one method's selector and signature match `CLLocationManagerDelegate`'s
    // `- (void)locationManagerDidChangeAuthorization:(CLLocationManager *)manager`.
    unsafe impl CLLocationManagerDelegate for LocationDelegate {
        #[unsafe(method(locationManagerDidChangeAuthorization:))]
        fn did_change_authorization(&self, _manager: &CLLocationManager) {
            let _ = self.ivars().sink.send(SystemEvent::WifiChanged);
        }
    }
);

impl WifiDelegate {
    fn new(sink: SystemSink) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { sink });
        // SAFETY: `NSObject`'s `init` on a freshly allocated object with its ivars set.
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { msg_send![super(this), init] }
    }
}

impl LocationDelegate {
    fn new(sink: SystemSink) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { sink });
        // SAFETY: `NSObject`'s `init` on a freshly allocated object with its ivars set.
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { msg_send![super(this), init] }
    }
}

/// The Wi-Fi name and Location authorization monitor.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacWifiMonitor;

/// The running monitor; dropping it stops the CoreWLAN events and clears the delegates.
struct WifiGuard {
    client: Retained<CWWiFiClient>,
    manager: Retained<CLLocationManager>,
    _wifi: Retained<WifiDelegate>,
    _location: Retained<LocationDelegate>,
}

impl MonitorGuard for WifiGuard {}

impl Drop for WifiGuard {
    fn drop(&mut self) {
        // SAFETY: stops this client's monitoring; an error only means nothing was monitored.
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let _ = unsafe { self.client.stopMonitoringAllEventsAndReturnError() };
        // SAFETY: clearing a weak delegate property on the live client.
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { self.client.setDelegate(None) };
        // SAFETY: clearing the weak delegate property on the live manager.
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { self.manager.setDelegate(None) };
    }
}

impl SystemMonitor for MacWifiMonitor {
    fn start(&self, sink: SystemSink) -> Result<Box<dyn MonitorGuard>, MonitorError> {
        if MainThreadMarker::new().is_none() {
            return Err(MonitorError::Refused);
        }
        let location = LocationDelegate::new(sink.clone());
        // SAFETY: a new manager on the main thread, whose run loop delivers its delegate calls.
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let manager = unsafe { CLLocationManager::new() };
        // SAFETY: the delegate conforms to `CLLocationManagerDelegate`; the guard keeps it alive
        // for as long as it is set (the property is weak).
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { manager.setDelegate(Some(ProtocolObject::from_ref(&*location))) };
        let wifi = WifiDelegate::new(sink);
        // SAFETY: the process-wide shared client.
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let client = unsafe { CWWiFiClient::sharedWiFiClient() };
        // SAFETY: the delegate conforms to `CWEventDelegate`; the guard keeps it alive while set.
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { client.setDelegate(Some(&wifi)) };
        // SAFETY: registers for SSID-change events on the live client.
        let started =
            // Reviewed per ADR 0010; the SAFETY comment above holds.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe { client.startMonitoringEventWithType_error(CWEventType::SSIDDidChange) };
        if started.is_err() {
            tracing::warn!(event = "wifi_monitor_partial", kind = "ssid_events_refused");
        }
        Ok(Box::new(WifiGuard {
            client,
            manager,
            _wifi: wifi,
            _location: location,
        }))
    }

    fn name(&self) -> &'static str {
        "wifi"
    }
}

/// The Location port: asks on a manager it keeps (main thread).
#[derive(Default)]
pub struct MacLocationAccess {
    manager: OnceCell<Retained<CLLocationManager>>,
}

impl std::fmt::Debug for MacLocationAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MacLocationAccess")
    }
}

impl LocationAccess for MacLocationAccess {
    fn request(&self) {
        if MainThreadMarker::new().is_none() {
            tracing::warn!(
                event = "location_request_refused",
                reason = "not_main_thread"
            );
            return;
        }
        let manager = self.manager.get_or_init(|| {
            // SAFETY: a new manager on the main thread; kept so the request can be answered.
            // Reviewed per ADR 0010; the SAFETY comment above holds.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe { CLLocationManager::new() }
        });
        // SAFETY: asks for when-in-use authorization on the live manager (main thread).
        // Reviewed per ADR 0010; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { manager.requestWhenInUseAuthorization() };
    }

    fn open_settings(&self) -> bool {
        super::macos::open_location_settings()
    }
}
