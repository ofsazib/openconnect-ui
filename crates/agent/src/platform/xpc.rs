//! libxpc for the Agent (task 030.01, ADR 0012): [`XpcConnector`], the Agent's only Helper
//! transport outside tests: one client connection per [`Link`] to the Helper's Mach service.
//!
//! One of the Agent modules that allow `unsafe` (ADR 0012; its own copy of the declarations, one
//! module per binary). Each `unsafe` block makes one libxpc / libdispatch call. Every owned
//! `xpc_object_t` is held by [`XpcObject`] or [`XpcClient`], whose `Drop` calls `xpc_release`;
//! their `Debug` prints no payload.
//!
//! The connection's handler runs on the Agent's private serial dispatch queue
//! (`<bundle id>.agent.xpc`): it reads the event (closed list: a dictionary goes through
//! [`open_envelope`], whose refusal cancels the connection and ends the link; the three named
//! errors become their [`LinkEvent`]; anything else cancels and ends the link) and `try_send`s
//! into the link's bounded channel ([`LINK_QUEUE`]); a full channel cancels the connection. It
//! never blocks. The Agent does not check the Helper's identity: it relies on the privileged
//! lookup (task 030.01 Known limit 8).

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use block2::{Block, RcBlock};
use ocui_core::ipc::{
    DATA_KEY, DataView, EnvelopeView, FrameTransport, LinkClosed, LinkEvent, MachServiceName,
    open_envelope,
};
use ocui_core::redact::Zeroizing;
use tokio::sync::mpsc;

use crate::runtime::helper_client::ClientError;
use crate::runtime::link::{Connector, LINK_QUEUE, Link};

type XpcObj = *mut c_void;

/// `XPC_CONNECTION_MACH_SERVICE_PRIVILEGED`.
const MACH_SERVICE_PRIVILEGED: u64 = 1 << 1;

#[allow(unsafe_code, reason = "libxpc and libdispatch declarations (ADR 0012)")]
unsafe extern "C" {
    static _xpc_type_dictionary: u8;
    static _xpc_type_data: u8;
    static _xpc_type_error: u8;
    static _xpc_error_connection_interrupted: u8;
    static _xpc_error_connection_invalid: u8;
    static _xpc_error_peer_code_signing_requirement: u8;

    fn xpc_retain(object: XpcObj) -> XpcObj;
    fn xpc_release(object: XpcObj);
    fn xpc_get_type(object: XpcObj) -> *const c_void;
    fn xpc_connection_create_mach_service(
        name: *const c_char,
        queue: *mut c_void,
        flags: u64,
    ) -> XpcObj;
    fn xpc_connection_set_event_handler(connection: XpcObj, handler: &Block<dyn Fn(XpcObj)>);
    fn xpc_connection_set_target_queue(connection: XpcObj, queue: *mut c_void);
    fn xpc_connection_resume(connection: XpcObj);
    fn xpc_connection_cancel(connection: XpcObj);
    fn xpc_connection_send_barrier(connection: XpcObj, barrier: &Block<dyn Fn()>);
    fn xpc_connection_send_message(connection: XpcObj, message: XpcObj);
    fn xpc_dictionary_create_empty() -> XpcObj;
    fn xpc_dictionary_set_data(dict: XpcObj, key: *const c_char, bytes: *const c_void, len: usize);
    fn xpc_dictionary_get_count(dict: XpcObj) -> usize;
    fn xpc_dictionary_get_value(dict: XpcObj, key: *const c_char) -> XpcObj;
    fn xpc_data_get_bytes_ptr(data: XpcObj) -> *const c_void;
    fn xpc_data_get_length(data: XpcObj) -> usize;

    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut c_void;
}

/// The `data` key as a C string.
const DATA_KEY_C: &CStr = c"data";
const _: () = assert!(DATA_KEY_C.to_bytes().len() == DATA_KEY.len());

/// The address of an exported libxpc constant (never read).
macro_rules! global {
    ($name:ident) => {
        (&raw const $name).cast::<c_void>()
    };
}

/// The Agent's serial dispatch queue (one per process, never released).
struct Queue(*mut c_void);

// SAFETY: a dispatch queue is a thread-safe object; the pointer is only passed to libxpc.
#[allow(unsafe_code, reason = "a dispatch queue is thread-safe (ADR 0012)")]
unsafe impl Send for Queue {}
// SAFETY: as above.
#[allow(unsafe_code, reason = "a dispatch queue is thread-safe (ADR 0012)")]
unsafe impl Sync for Queue {}

#[allow(unsafe_code, reason = "libdispatch call (ADR 0012)")]
fn queue() -> *mut c_void {
    static QUEUE: OnceLock<Queue> = OnceLock::new();
    QUEUE
        .get_or_init(|| {
            let label = CString::new(format!("{}.agent.xpc", ocui_core::BUNDLE_ID))
                .unwrap_or_else(|_| c"agent.xpc".to_owned());
            // SAFETY: `label` is a valid C string (copied by libdispatch); a null attribute is a
            // serial queue.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            Queue(unsafe { dispatch_queue_create(label.as_ptr(), std::ptr::null()) })
        })
        .0
}

/// An owned XPC object (one reference); `Drop` releases it. Not `Send`.
struct XpcObject(NonNull<c_void>);

impl Drop for XpcObject {
    #[allow(unsafe_code, reason = "libxpc release (ADR 0012)")]
    fn drop(&mut self) {
        // SAFETY: `self` owns one reference to a live XPC object.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { xpc_release(self.0.as_ptr()) }
    }
}

impl std::fmt::Debug for XpcObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("XpcObject(..)")
    }
}

/// An owned, resumed client connection. `Send + Sync`: libxpc connections are thread-safe.
/// `Drop` cancels it (behind a send barrier), then releases it.
struct XpcClient {
    ptr: NonNull<c_void>,
    cancelled: Arc<AtomicBool>,
}

// SAFETY: libxpc documents connections as safe to use from any thread; the only state here is
// the pointer and an atomic flag.
#[allow(unsafe_code, reason = "libxpc connections are thread-safe (ADR 0012)")]
unsafe impl Send for XpcClient {}
// SAFETY: as above.
#[allow(unsafe_code, reason = "libxpc connections are thread-safe (ADR 0012)")]
unsafe impl Sync for XpcClient {}

impl std::fmt::Debug for XpcClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("XpcClient(..)")
    }
}

impl Drop for XpcClient {
    #[allow(unsafe_code, reason = "libxpc release (ADR 0012)")]
    fn drop(&mut self) {
        self.cancel();
        // SAFETY: `self` owns one reference to a live, resumed connection.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { xpc_release(self.ptr.as_ptr()) }
    }
}

impl FrameTransport for XpcClient {
    #[allow(unsafe_code, reason = "libxpc message calls (ADR 0012)")]
    fn send(&self, frame: &[u8]) -> Result<(), LinkClosed> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(LinkClosed);
        }
        // SAFETY: returns a new empty dictionary (+1), owned by `dict`.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let dict = NonNull::new(unsafe { xpc_dictionary_create_empty() })
            .map(XpcObject)
            .ok_or(LinkClosed)?;
        // SAFETY: `dict` is a live dictionary, the key a C string, `frame` valid for its length
        // (libxpc copies the bytes); the connection is live (owned by `self`).
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            xpc_dictionary_set_data(
                dict.0.as_ptr(),
                DATA_KEY_C.as_ptr(),
                frame.as_ptr().cast(),
                frame.len(),
            );
            xpc_connection_send_message(self.ptr.as_ptr(), dict.0.as_ptr());
        }
        Ok(())
    }

    fn cancel(&self) {
        cancel_on(self.ptr.as_ptr(), &self.cancelled);
    }
}

/// Marks `conn` cancelled, then cancels it behind a send barrier (frames sent before go out).
#[allow(unsafe_code, reason = "libxpc barrier and cancel (ADR 0012)")]
fn cancel_on(conn: XpcObj, cancelled: &AtomicBool) {
    if cancelled.swap(true, Ordering::AcqRel) {
        return;
    }
    // SAFETY: `conn` is live; the barrier block owns the reference taken here.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let raw = unsafe { xpc_retain(conn) } as usize;
    let barrier = RcBlock::new(move || {
        // SAFETY: the reference retained above keeps the connection alive; run once.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            xpc_connection_cancel(raw as XpcObj);
            xpc_release(raw as XpcObj);
        }
    });
    // SAFETY: `conn` is live; libxpc copies the block.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { xpc_connection_send_barrier(conn, &barrier) }
}

/// What one event of the Agent's connection becomes (closed list): a dictionary that
/// [`open_envelope`] accepts → its frame; any other dictionary → `None` (refused); the three
/// named errors → their event; any other object → `None` (refused).
#[allow(unsafe_code, reason = "libxpc reads of a received object (ADR 0012)")]
fn classify(object: XpcObj) -> Option<LinkEvent> {
    // SAFETY: `object` is live for the handler call.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let ty = unsafe { xpc_get_type(object) };
    if ty == global!(_xpc_type_error) {
        let p = object.cast_const().cast::<c_void>();
        return if p == global!(_xpc_error_connection_interrupted) {
            Some(LinkEvent::Interrupted)
        } else if p == global!(_xpc_error_connection_invalid) {
            Some(LinkEvent::Invalid)
        } else if p == global!(_xpc_error_peer_code_signing_requirement) {
            Some(LinkEvent::PeerRejected)
        } else {
            None
        };
    }
    if ty != global!(_xpc_type_dictionary) {
        return None;
    }
    // SAFETY: `object` is a dictionary (checked above).
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let (keys, value) = unsafe {
        (
            xpc_dictionary_get_count(object),
            xpc_dictionary_get_value(object, DATA_KEY_C.as_ptr()),
        )
    };
    let data = if value.is_null() {
        DataView::Missing
    // SAFETY: `value` is a live object owned by the dictionary.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    } else if unsafe { xpc_get_type(value) } != global!(_xpc_type_data) {
        DataView::NotData
    } else {
        // SAFETY: `value` is a data object owned by the dictionary, live for this call; its
        // bytes are immutable and `len` long (a null pointer only for 0 bytes).
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        DataView::Bytes(unsafe {
            let len = xpc_data_get_length(value);
            let ptr = xpc_data_get_bytes_ptr(value).cast::<u8>();
            if ptr.is_null() || len == 0 {
                &[][..]
            } else {
                std::slice::from_raw_parts(ptr, len)
            }
        })
    };
    open_envelope(EnvelopeView::Dictionary { keys, data })
        .ok()
        .map(|frame| LinkEvent::Frame(Zeroizing::new(frame.to_vec())))
}

/// Resumes the suspended client connection `ptr` (+1, owned) with the link handler and returns
/// the link.
#[allow(unsafe_code, reason = "libxpc handler and resume (ADR 0012)")]
fn link_over(ptr: NonNull<c_void>) -> Link {
    let (tx, rx) = mpsc::channel(LINK_QUEUE);
    let slot = Mutex::new(Some(tx));
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancelled);
    let raw = ptr.as_ptr() as usize;
    let block = RcBlock::new(move |event: XpcObj| {
        let mut sender = slot.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(tx) = sender.as_ref() else {
            return;
        };
        let ended = match classify(event) {
            Some(e @ LinkEvent::Frame(_)) => tx.try_send(e).is_err(),
            Some(e) => {
                let _ = tx.try_send(e);
                true
            }
            None => {
                tracing::warn!(event = "helper_reply_refused");
                true
            }
        };
        if ended {
            *sender = None;
            cancel_on(raw as XpcObj, &flag);
        }
    });
    // SAFETY: `ptr` is a live suspended connection; libxpc copies the block; the handler holds
    // the connection unretained, valid while libxpc runs it; resumed once.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        xpc_connection_set_target_queue(ptr.as_ptr(), queue());
        xpc_connection_set_event_handler(ptr.as_ptr(), &block);
        xpc_connection_resume(ptr.as_ptr());
    }
    Link::new(Box::new(XpcClient { ptr, cancelled }), rx)
}

/// Connects to the Helper's Mach service.
#[derive(Debug, Clone)]
pub struct XpcConnector {
    service: MachServiceName,
    privileged: bool,
}

impl XpcConnector {
    /// A connector to `service`; `privileged`: the system-domain lookup (the installed
    /// `LaunchDaemon`), else the per-user lookup (debug builds' `--test-mach-service`).
    #[must_use]
    pub fn new(service: MachServiceName, privileged: bool) -> Self {
        Self {
            service,
            privileged,
        }
    }
}

impl Connector for XpcConnector {
    #[allow(unsafe_code, reason = "libxpc client connection (ADR 0012)")]
    fn open(&self) -> Result<Link, ClientError> {
        let name = CString::new(self.service.as_str()).map_err(|_| ClientError::NotRunning)?;
        let flags = if self.privileged {
            MACH_SERVICE_PRIVILEGED
        } else {
            0
        };
        // SAFETY: `name` is a valid C string (libxpc copies it); the queue lives forever.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let ptr = unsafe { xpc_connection_create_mach_service(name.as_ptr(), queue(), flags) };
        let ptr = NonNull::new(ptr).ok_or(ClientError::NotRunning)?;
        Ok(link_over(ptr))
    }

    fn name(&self) -> String {
        self.service.to_string()
    }
}

#[cfg(test)]
mod tests {
    //! T40: the Agent's handler refuses every reply shape but `{data: <frame>}`.

    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use std::time::Duration;

    use ocui_core::ipc::{Reply, encode};

    use super::*;

    #[allow(unsafe_code, reason = "test-only libxpc declarations (ADR 0012)")]
    unsafe extern "C" {
        static _xpc_type_connection: u8;
        fn xpc_connection_create(name: *const c_char, queue: *mut c_void) -> XpcObj;
        fn xpc_endpoint_create(connection: XpcObj) -> XpcObj;
        fn xpc_connection_create_from_endpoint(endpoint: XpcObj) -> XpcObj;
        fn xpc_string_create(s: *const c_char) -> XpcObj;
        fn xpc_dictionary_set_value(dict: XpcObj, key: *const c_char, value: XpcObj);
        fn xpc_data_create(bytes: *const c_void, len: usize) -> XpcObj;
    }

    type Reply2 = Box<dyn Fn(XpcObj) + Send + Sync>;

    /// An anonymous listener acting as the Helper: each message is answered by `reply`.
    #[allow(unsafe_code, reason = "test listener (ADR 0012)")]
    fn listener(reply: Reply2) -> (XpcObject, XpcObject) {
        let reply = Arc::new(reply);
        // SAFETY: test-only libxpc calls on objects this test owns; every connection is given a
        // handler and resumed; peers are retained for the test's lifetime (leaked).
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let l = xpc_connection_create(std::ptr::null(), queue());
            let block = RcBlock::new(move |peer: XpcObj| {
                if xpc_get_type(peer) != global!(_xpc_type_connection) {
                    return;
                }
                let peer = xpc_retain(peer);
                let r = Arc::clone(&reply);
                let raw = peer as usize;
                let handler = RcBlock::new(move |msg: XpcObj| {
                    if xpc_get_type(msg) == global!(_xpc_type_dictionary) {
                        r(raw as XpcObj);
                    }
                });
                xpc_connection_set_event_handler(peer, &handler);
                xpc_connection_resume(peer);
            });
            xpc_connection_set_event_handler(l, &block);
            xpc_connection_resume(l);
            let ep = xpc_endpoint_create(l);
            (
                XpcObject(NonNull::new(l).unwrap()),
                XpcObject(NonNull::new(ep).unwrap()),
            )
        }
    }

    #[allow(unsafe_code, reason = "test client (ADR 0012)")]
    fn client(ep: &XpcObject) -> Link {
        // SAFETY: `ep` is a live endpoint; returns +1, owned by the link.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let ptr = unsafe { xpc_connection_create_from_endpoint(ep.0.as_ptr()) };
        link_over(NonNull::new(ptr).unwrap())
    }

    #[allow(unsafe_code, reason = "test reply shapes (ADR 0012)")]
    fn send_shape(peer: XpcObj, shape: usize) {
        let frame = encode(&Reply::Kicked {}).unwrap();
        // SAFETY: builds a dictionary (+1, released after the send) and sends it on the live
        // peer connection.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let dict = xpc_dictionary_create_empty();
            let data = |b: &[u8]| xpc_data_create(b.as_ptr().cast(), b.len());
            let over = vec![b'x'; ocui_core::ipc::MAX_ENVELOPE_LEN + 1];
            match shape {
                0 => xpc_dictionary_set_value(dict, DATA_KEY_C.as_ptr(), data(&frame)),
                1 => {}
                2 => {
                    xpc_dictionary_set_value(dict, DATA_KEY_C.as_ptr(), data(&frame));
                    xpc_dictionary_set_value(dict, c"x".as_ptr(), xpc_string_create(c"y".as_ptr()));
                }
                3 => xpc_dictionary_set_value(dict, c"x".as_ptr(), data(&frame)),
                4 => xpc_dictionary_set_value(
                    dict,
                    DATA_KEY_C.as_ptr(),
                    xpc_string_create(c"s".as_ptr()),
                ),
                5 => xpc_dictionary_set_value(dict, DATA_KEY_C.as_ptr(), data(&over)),
                _ => xpc_dictionary_set_value(dict, DATA_KEY_C.as_ptr(), data(&[])),
            }
            xpc_connection_send_message(peer, dict);
            xpc_release(dict);
        }
    }

    /// T40 (validate at the boundary): each refused reply shape ends the link with nothing
    /// decoded; the valid shape (row 0) is decoded.
    #[tokio::test(flavor = "multi_thread")]
    async fn helper_reply_shapes_refused() {
        for shape in 0..7usize {
            let (_l, ep) = listener(Box::new(move |peer| send_shape(peer, shape)));
            let mut link = client(&ep);
            link.send(&encode(&ocui_core::ipc::Request::Ping {}).unwrap())
                .unwrap();
            let got = tokio::time::timeout(Duration::from_secs(10), link.recv())
                .await
                .unwrap();
            if shape == 0 {
                assert_eq!(got, Ok(Reply::Kicked {}), "valid shape");
            } else {
                assert!(
                    matches!(got, Err(ClientError::Closed | ClientError::NotRunning)),
                    "shape {shape}: {got:?}"
                );
            }
        }
    }

    /// AC 6: the owning wrappers' `Debug` prints no payload.
    #[allow(unsafe_code, reason = "test object (ADR 0012)")]
    #[test]
    fn debug_prints_no_payload() {
        // SAFETY: a new data object (+1) owned by `obj`.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let obj = XpcObject(
            NonNull::new(unsafe { xpc_data_create(b"PLANTED-SECRET-7f3a".as_ptr().cast(), 19) })
                .unwrap(),
        );
        assert_eq!(format!("{obj:?}"), "XpcObject(..)");
        let c = XpcConnector::new("a.b".parse().unwrap(), false);
        assert!(!format!("{c:?}").contains("PLANTED"));
    }
}
