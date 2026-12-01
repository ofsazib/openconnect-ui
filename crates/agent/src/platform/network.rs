//! The network path adapter (task 014): the `SystemConfiguration` dynamic store through the
//! `system-configuration` crate's safe API.
//!
//! [`MacNetworkMonitor::start`] spawns the thread `network-monitor`, which creates a dynamic
//! store session watching exactly `State:/Network/Global/IPv4` and `State:/Network/Global/IPv6`,
//! adds its run-loop source to the thread's run loop (default mode) and sends one
//! [`SystemEvent::Path`] at start and one on each change callback. Each reading serializes both
//! values to XML property lists (`CFPropertyListCreateData`) and reads `PrimaryInterface` and
//! `Router` with [`ocui_core::netwatch::plist_top_string`]; [`PathSample::from_globals`]
//! classifies them. The thread runs the loop in 1 s slices until the guard sets its stop flag
//! (the guard also stops the run loop, then joins the thread). Logs carry kinds only, never an
//! interface name or address.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use core_foundation::array::CFArray;
use core_foundation::base::TCFType;
use core_foundation::propertylist::{create_data, kCFPropertyListXMLFormat_v1_0};
use core_foundation::runloop::CFRunLoop;
use core_foundation::string::CFString;
use ocui_core::netwatch::{PathSample, plist_top_string};
use system_configuration::dynamic_store::{
    SCDynamicStore, SCDynamicStoreBuilder, SCDynamicStoreCallBackContext,
};

use crate::runtime::system::{MonitorError, MonitorGuard, SystemEvent, SystemMonitor, SystemSink};

/// The two watched keys (closed list).
pub const WATCHED_KEYS: [&str; 2] = ["State:/Network/Global/IPv4", "State:/Network/Global/IPv6"];

/// The monitor thread's name.
pub const MONITOR_THREAD: &str = "network-monitor";

/// The run loop's default mode, by name (run-loop modes compare by string value; the
/// `kCFRunLoopDefaultMode` constant itself is an extern static, unsafe to read).
const DEFAULT_MODE: &str = "kCFRunLoopDefaultMode";

/// One slice of the run loop between stop-flag checks.
const SLICE: Duration = Duration::from_secs(1);

/// The dynamic-store network monitor.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacNetworkMonitor;

/// `(PrimaryInterface, Router)` of one global key, `None` when the key is absent.
fn read_global(store: &SCDynamicStore, key: &'static str) -> Option<(String, Option<String>)> {
    let value = store.get(CFString::from_static_string(key))?;
    let Ok(data) = create_data(value.as_CFTypeRef(), kCFPropertyListXMLFormat_v1_0) else {
        tracing::debug!(event = "network_read_failed", what = "serialize");
        return Some((String::new(), None));
    };
    let Ok(xml) = std::str::from_utf8(data.bytes()) else {
        return Some((String::new(), None));
    };
    // A key without `PrimaryInterface` holds no primary (an empty name is `Invalid`).
    let name = plist_top_string(xml, "PrimaryInterface")?;
    let router = plist_top_string(xml, "Router").map(str::to_owned);
    Some((name.to_owned(), router))
}

/// The current sample of `store`.
fn read_sample(store: &SCDynamicStore) -> PathSample {
    let v4 = read_global(store, WATCHED_KEYS[0]);
    let v6 = read_global(store, WATCHED_KEYS[1]);
    let side =
        |s: &Option<(String, Option<String>)>| s.as_ref().map(|(n, r)| (n.clone(), r.clone()));
    let (v4, v6) = (side(&v4), side(&v6));
    PathSample::from_globals(
        v4.as_ref().map(|(n, r)| (n.as_str(), r.as_deref())),
        v6.as_ref().map(|(n, r)| (n.as_str(), r.as_deref())),
    )
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature the system-configuration callback type requires"
)]
fn on_change(store: SCDynamicStore, _changed: CFArray<CFString>, sink: &mut SystemSink) {
    let _ = sink.send(SystemEvent::Path(read_sample(&store)));
}

/// The thread's run loop (once it has one) and the stop flag.
#[derive(Default)]
struct Shared {
    run_loop: Mutex<Option<CFRunLoop>>,
    stop: AtomicBool,
}

struct NetworkGuard {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl MonitorGuard for NetworkGuard {}

impl Drop for NetworkGuard {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Ok(run_loop) = self.shared.run_loop.lock()
            && let Some(run_loop) = run_loop.as_ref()
        {
            run_loop.stop();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(sink: &SystemSink, shared: &Shared) {
    let context = SCDynamicStoreCallBackContext {
        callout: on_change,
        info: sink.clone(),
    };
    let Some(store) = SCDynamicStoreBuilder::new("ocui-network-monitor")
        .callback_context(context)
        .build()
    else {
        tracing::warn!(
            event = "system_monitor_failed",
            monitor = "network",
            what = "store"
        );
        return;
    };
    let keys = CFArray::from_CFTypes(&WATCHED_KEYS.map(CFString::from_static_string));
    let patterns: CFArray<CFString> = CFArray::from_CFTypes(&[]);
    if !store.set_notification_keys(&keys, &patterns) {
        tracing::warn!(
            event = "system_monitor_failed",
            monitor = "network",
            what = "keys"
        );
        return;
    }
    let Some(source) = store.create_run_loop_source() else {
        tracing::warn!(
            event = "system_monitor_failed",
            monitor = "network",
            what = "source"
        );
        return;
    };
    let mode = CFString::from_static_string(DEFAULT_MODE);
    let run_loop = CFRunLoop::get_current();
    run_loop.add_source(&source, mode.as_concrete_TypeRef());
    if let Ok(mut slot) = shared.run_loop.lock() {
        *slot = Some(run_loop);
    }
    let _ = sink.send(SystemEvent::Path(read_sample(&store)));
    while !shared.stop.load(Ordering::SeqCst) {
        CFRunLoop::run_in_mode(mode.as_concrete_TypeRef(), SLICE, false);
    }
}

impl SystemMonitor for MacNetworkMonitor {
    fn start(&self, sink: SystemSink) -> Result<Box<dyn MonitorGuard>, MonitorError> {
        let shared = Arc::new(Shared::default());
        let thread_shared = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name(MONITOR_THREAD.to_owned())
            .spawn(move || run(&sink, &thread_shared))
            .map_err(|_| MonitorError::Thread)?;
        Ok(Box::new(NetworkGuard {
            shared,
            thread: Some(thread),
        }))
    }

    fn name(&self) -> &'static str {
        "network"
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::runtime::reconnect::DriverMsg;

    /// OS event (real dynamic store): the monitor sends an initial sample from its own thread;
    /// dropping the guard stops and joins it.
    #[test]
    fn monitor_sends_an_initial_sample() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let guard = MacNetworkMonitor.start(SystemSink::new(tx)).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        let msg = loop {
            if let Ok(msg) = rx.try_recv() {
                break msg;
            }
            assert!(Instant::now() < end, "no initial sample");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(matches!(msg, DriverMsg::Path(_)), "{msg:?}");
        let t0 = Instant::now();
        drop(guard);
        assert!(t0.elapsed() < Duration::from_secs(3));
    }
}
