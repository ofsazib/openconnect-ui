//! The OS events the Agent reacts to (task 014): sleep, wake, the network path and (task 023)
//! Wi-Fi name and Location authorization changes, through the [`SystemMonitor`] port. The macOS
//! adapters are `platform::power` (`NSWorkspace` sleep/wake), `platform::network` (the
//! `SystemConfiguration` dynamic store) and `platform::wifi` (CoreWLAN SSID events, CoreLocation
//! authorization changes); tests use fakes.
//!
//! A monitor calls [`SystemSink::send`] from whatever thread the OS calls it on (the main thread
//! for `NSWorkspace` and CoreLocation, the `network-monitor` thread for the dynamic store,
//! CoreWLAN's own queue for its events). `send` puts one
//! message on the Reconnect policy driver's unbounded channel: it takes no lock that is held
//! across a wait and does no I/O, so a notification handler returns at once.

use ocui_core::netwatch::PathSample;

use super::reconnect::{DriverMsg, DriverSender};

/// What a monitor reports (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemEvent {
    /// The Mac is about to sleep.
    WillSleep,
    /// The Mac woke.
    DidWake,
    /// A reading of the network path (on start and on each change).
    Path(PathSample),
    /// The Wi-Fi name or the Location authorization changed (task 023); carries no name.
    WifiChanged,
}

impl SystemEvent {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::WillSleep => "will_sleep",
            Self::DidWake => "did_wake",
            Self::Path(_) => "path",
            Self::WifiChanged => "wifi_changed",
        }
    }
}

/// Where monitors send their events: the Reconnect policy driver.
#[derive(Debug, Clone)]
pub struct SystemSink(DriverSender);

impl SystemSink {
    /// A sink that feeds the driver behind `driver`.
    #[must_use]
    pub const fn new(driver: DriverSender) -> Self {
        Self(driver)
    }

    /// Queues `event` for the driver; `false` when the driver is gone. Never waits.
    #[must_use]
    pub fn send(&self, event: SystemEvent) -> bool {
        let msg = match event {
            SystemEvent::WillSleep => DriverMsg::WillSleep,
            SystemEvent::DidWake => DriverMsg::DidWake,
            SystemEvent::Path(sample) => DriverMsg::Path(sample),
            SystemEvent::WifiChanged => DriverMsg::WifiChanged,
        };
        self.0.send(msg).is_ok()
    }
}

/// Why a monitor could not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MonitorError {
    /// The OS refused to create the observer or the store.
    #[error("the OS refused the monitor")]
    Refused,
    /// Its thread could not start.
    #[error("the monitor thread could not start")]
    Thread,
}

/// A running monitor; dropping it stops it.
pub trait MonitorGuard {}

/// A source of [`SystemEvent`]s.
pub trait SystemMonitor {
    /// Starts sending events to `sink` until the returned guard is dropped.
    ///
    /// # Errors
    /// When the OS refuses the observer, or its thread can't start.
    fn start(&self, sink: SystemSink) -> Result<Box<dyn MonitorGuard>, MonitorError>;

    /// The monitor's name, for logs.
    fn name(&self) -> &'static str;
}
