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
//! across a wait and does no I/O, so a notification handler returns at once. With a UI tap
//! ([`SystemSink::with_ui`], task 043) `WillSleep` and `DidWake` are also sent to the main
//! thread as `UiMsg::Power` (the popover closes on them); `Path` and `WifiChanged` are not.

use std::sync::Arc;

use ocui_core::netwatch::PathSample;

use super::reconnect::{DriverMsg, DriverSender};
use super::{PowerEvent, UiMsg, UiSink};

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

/// Where monitors send their events: the Reconnect policy driver, and with
/// [`SystemSink::with_ui`] the sleep and wake events also to the UI as `UiMsg::Power`
/// (task 043).
#[derive(Clone)]
pub struct SystemSink {
    driver: DriverSender,
    ui: Option<Arc<dyn UiSink>>,
}

impl std::fmt::Debug for SystemSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemSink")
            .field("driver", &self.driver)
            .field("ui", &self.ui.is_some())
            .finish()
    }
}

impl SystemSink {
    /// A sink that feeds the driver behind `driver`.
    #[must_use]
    pub const fn new(driver: DriverSender) -> Self {
        Self { driver, ui: None }
    }

    /// The same sink, also sending `WillSleep` and `DidWake` to `ui` as `UiMsg::Power`.
    #[must_use]
    pub fn with_ui(self, ui: Arc<dyn UiSink>) -> Self {
        Self {
            ui: Some(ui),
            ..self
        }
    }

    /// Queues `event` for the driver (and, for sleep and wake, the UI tap); `false` when the
    /// driver is gone. Never waits.
    #[must_use]
    pub fn send(&self, event: SystemEvent) -> bool {
        let (msg, power) = match event {
            SystemEvent::WillSleep => (DriverMsg::WillSleep, Some(PowerEvent::WillSleep)),
            SystemEvent::DidWake => (DriverMsg::DidWake, Some(PowerEvent::DidWake)),
            SystemEvent::Path(sample) => (DriverMsg::Path(sample), None),
            SystemEvent::WifiChanged => (DriverMsg::WifiChanged, None),
        };
        if let (Some(ui), Some(power)) = (&self.ui, power) {
            let _ = ui.send(UiMsg::Power(power));
        }
        self.driver.send(msg).is_ok()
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::mpsc;

    use super::*;

    struct Chan(Mutex<mpsc::Sender<UiMsg>>);

    impl UiSink for Chan {
        fn send(&self, msg: UiMsg) -> bool {
            self.0.lock().is_ok_and(|tx| tx.send(msg).is_ok())
        }
    }

    /// Task 043 T25: sleep and wake go to the driver and, with a tap, to the UI as `Power`;
    /// `Path` and `WifiChanged` go to the driver only; without a tap nothing reaches the UI.
    #[test]
    fn sink_taps_sleep_and_wake_to_ui() {
        let (dtx, mut drx) = tokio::sync::mpsc::unbounded_channel();
        let (utx, urx) = mpsc::channel();
        let sink = SystemSink::new(dtx.clone()).with_ui(Arc::new(Chan(Mutex::new(utx))));
        assert!(sink.send(SystemEvent::WillSleep));
        assert!(sink.send(SystemEvent::DidWake));
        assert!(sink.send(SystemEvent::WifiChanged));
        assert!(matches!(drx.try_recv(), Ok(DriverMsg::WillSleep)));
        assert!(matches!(drx.try_recv(), Ok(DriverMsg::DidWake)));
        assert!(matches!(drx.try_recv(), Ok(DriverMsg::WifiChanged)));
        assert_eq!(
            urx.try_recv().ok(),
            Some(UiMsg::Power(PowerEvent::WillSleep))
        );
        assert_eq!(urx.try_recv().ok(), Some(UiMsg::Power(PowerEvent::DidWake)));
        assert!(urx.try_recv().is_err(), "WifiChanged is not tapped");
        assert!(format!("{sink:?}").contains("ui: true"));

        let plain = SystemSink::new(dtx);
        assert!(plain.send(SystemEvent::WillSleep));
        assert!(matches!(drx.try_recv(), Ok(DriverMsg::WillSleep)));
        assert!(format!("{plain:?}").contains("ui: false"));
    }
}
