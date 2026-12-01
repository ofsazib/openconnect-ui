//! Test fakes of the Wi-Fi and Location ports (task 023): a settable reading, a gate that holds
//! a read, the thread names of the reads, and counters of the Location calls.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use ocui_core::trust::{LocationAccess, LocationAuth, Ssid, SsidRead, WifiInfo, WifiReading};

/// A Wi-Fi fake: reads like the macOS adapter (no name unless asked for and authorized).
pub struct FakeWifi {
    auth: Mutex<LocationAuth>,
    ssid: Mutex<Option<Ssid>>,
    calls: AtomicUsize,
    threads: Mutex<Vec<String>>,
    gate: (Mutex<bool>, Condvar),
}

impl FakeWifi {
    /// A fake with `auth` and the current name `ssid`; its gate is open.
    pub fn new(auth: LocationAuth, ssid: Option<&str>) -> Arc<Self> {
        Arc::new(Self {
            auth: Mutex::new(auth),
            ssid: Mutex::new(ssid.map(|s| Ssid::parse(s).unwrap())),
            calls: AtomicUsize::new(0),
            threads: Mutex::default(),
            gate: (Mutex::new(true), Condvar::new()),
        })
    }

    /// Sets the authorization and the current name.
    pub fn set(&self, auth: LocationAuth, ssid: Option<&str>) {
        *self.auth.lock().unwrap() = auth;
        *self.ssid.lock().unwrap() = ssid.map(|s| Ssid::parse(s).unwrap());
    }

    /// The reads so far.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// Waits until at least `n` reads started, 10 s at most (task 023.01).
    #[allow(dead_code, reason = "used by trusted_flow only")]
    pub fn wait_calls(&self, n: usize) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while self.calls() < n {
            assert!(
                std::time::Instant::now() < end,
                "no {n} Wi-Fi read(s) within 10 s (got {})",
                self.calls()
            );
            std::thread::yield_now();
        }
    }

    /// The thread names of the reads.
    pub fn threads(&self) -> Vec<String> {
        self.threads.lock().unwrap().clone()
    }

    /// Closes (`false`) or opens (`true`) the gate a read waits on.
    pub fn set_gate(&self, open: bool) {
        *self.gate.0.lock().unwrap() = open;
        self.gate.1.notify_all();
    }
}

impl WifiInfo for FakeWifi {
    fn read(&self, want_ssid: bool) -> WifiReading {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let name = std::thread::current().name().unwrap_or("").to_owned();
        self.threads.lock().unwrap().push(name);
        let mut open = self.gate.0.lock().unwrap();
        while !*open {
            open = self.gate.1.wait(open).unwrap();
        }
        drop(open);
        let auth = *self.auth.lock().unwrap();
        let ssid = if want_ssid && auth.is_authorized() {
            SsidRead::Read(self.ssid.lock().unwrap().clone())
        } else {
            SsidRead::NotRead
        };
        WifiReading { auth, ssid }
    }
}

/// A Location fake counting its calls.
#[derive(Clone, Default)]
pub struct FakeLocation {
    /// `request` calls.
    pub requests: Arc<AtomicUsize>,
    /// `open_settings` calls.
    pub opens: Arc<AtomicUsize>,
}

impl LocationAccess for FakeLocation {
    fn request(&self) {
        self.requests.fetch_add(1, Ordering::SeqCst);
    }
    fn open_settings(&self) -> bool {
        self.opens.fetch_add(1, Ordering::SeqCst);
        true
    }
}

/// A fake with Location not asked yet and no name (what the start-up read of the other flows
/// sees: nothing is trusted).
pub fn none() -> Arc<FakeWifi> {
    FakeWifi::new(LocationAuth::NotDetermined, None)
}

/// A boxed Location fake.
pub fn no_location() -> Box<dyn LocationAccess> {
    Box::new(FakeLocation::default())
}
