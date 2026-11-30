//! libxpc for the Helper (task 030.01, ADR 0012): the XPC Mach service listener, its peer
//! connections, the per-message audit token and the code-signing requirement.
//!
//! The Helper's only module that allows `unsafe` (its crate's lint level is `deny`; every other
//! module forbids it). Each `unsafe` block makes one libxpc / libdispatch / libbsm call or reads
//! one exported constant's address. Every owned `xpc_object_t` is held by [`XpcObject`] or
//! [`XpcConnection`], whose `Drop` calls `xpc_release`; their `Debug` prints no payload.
//!
//! Handlers run on one private serial dispatch queue (`<bundle id>.helper.xpc`). They only read
//! the event into an [`Inbound`] ([`view`]) and call the server's code, which never blocks.

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use block2::{Block, RcBlock};
use ocui_core::ipc::{
    DATA_KEY, DataView, EnvelopeView, FrameTransport, Inbound, LinkClosed, MachServiceName,
    XpcErrorKind,
};

type XpcObj = *mut c_void;

/// `audit_token_t`.
#[repr(C)]
#[derive(Clone, Copy)]
struct AuditToken {
    val: [u32; 8],
}

/// `XPC_CONNECTION_MACH_SERVICE_LISTENER`.
const MACH_SERVICE_LISTENER: u64 = 1;

#[allow(unsafe_code, reason = "libbsm declaration (ADR 0012)")]
#[link(name = "bsm")]
unsafe extern "C" {
    fn audit_token_to_euid(token: AuditToken) -> u32;
}

#[allow(unsafe_code, reason = "libxpc and libdispatch declarations (ADR 0012)")]
unsafe extern "C" {
    static _xpc_type_dictionary: u8;
    static _xpc_type_data: u8;
    static _xpc_type_connection: u8;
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
    fn xpc_connection_set_peer_code_signing_requirement(
        connection: XpcObj,
        requirement: *const c_char,
    ) -> i32;
    fn xpc_dictionary_create_empty() -> XpcObj;
    fn xpc_dictionary_set_data(dict: XpcObj, key: *const c_char, bytes: *const c_void, len: usize);
    fn xpc_dictionary_get_count(dict: XpcObj) -> usize;
    fn xpc_dictionary_get_value(dict: XpcObj, key: *const c_char) -> XpcObj;
    /// SPI: not in the SDK headers (task 030.01 Known limit 5); exported by libxpc.
    fn xpc_dictionary_get_audit_token(dict: XpcObj, token: *mut AuditToken);
    fn xpc_data_get_bytes_ptr(data: XpcObj) -> *const c_void;
    fn xpc_data_get_length(data: XpcObj) -> usize;

    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut c_void;
}

#[cfg(test)]
#[allow(unsafe_code, reason = "libxpc test-only declarations (ADR 0012)")]
unsafe extern "C" {
    fn xpc_connection_create(name: *const c_char, queue: *mut c_void) -> XpcObj;
    fn xpc_endpoint_create(connection: XpcObj) -> XpcObj;
    fn xpc_connection_create_from_endpoint(endpoint: XpcObj) -> XpcObj;
    fn xpc_string_create(s: *const c_char) -> XpcObj;
    fn xpc_int64_create(v: i64) -> XpcObj;
    fn xpc_dictionary_set_value(dict: XpcObj, key: *const c_char, value: XpcObj);
    fn xpc_data_create(bytes: *const c_void, len: usize) -> XpcObj;
}

/// The `data` key as a C string.
const DATA_KEY_C: &CStr = c"data";
const _: () = assert!(DATA_KEY_C.to_bytes().len() == DATA_KEY.len());

/// The Helper's serial dispatch queue (one per process, never released).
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
            let label = CString::new(format!("{}.helper.xpc", ocui_core::BUNDLE_ID))
                .unwrap_or_else(|_| c"helper.xpc".to_owned());
            // SAFETY: `label` is a valid C string (copied by libdispatch); a null attribute is a
            // serial queue.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            Queue(unsafe { dispatch_queue_create(label.as_ptr(), std::ptr::null()) })
        })
        .0
}

/// An owned XPC object (one reference); `Drop` releases it. Not `Send`.
pub struct XpcObject(NonNull<c_void>);

impl XpcObject {
    /// Takes ownership of a +1 reference; `None` for null.
    fn from_owned(ptr: XpcObj) -> Option<Self> {
        NonNull::new(ptr).map(Self)
    }

    fn as_ptr(&self) -> XpcObj {
        self.0.as_ptr()
    }
}

impl Drop for XpcObject {
    #[allow(unsafe_code, reason = "libxpc release (ADR 0012)")]
    fn drop(&mut self) {
        // SAFETY: `self` owns one reference to a live XPC object.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { xpc_release(self.as_ptr()) }
    }
}

impl std::fmt::Debug for XpcObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("XpcObject(..)")
    }
}

/// An owned XPC connection (one reference). `Send + Sync`: libxpc connections are thread-safe.
/// `Drop` cancels it, then releases it.
pub struct XpcConnection {
    ptr: NonNull<c_void>,
    cancelled: Arc<AtomicBool>,
}

// SAFETY: libxpc documents connections as safe to use from any thread; the only state here is
// the pointer and an atomic flag.
#[allow(unsafe_code, reason = "libxpc connections are thread-safe (ADR 0012)")]
unsafe impl Send for XpcConnection {}
// SAFETY: as above.
#[allow(unsafe_code, reason = "libxpc connections are thread-safe (ADR 0012)")]
unsafe impl Sync for XpcConnection {}

impl std::fmt::Debug for XpcConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("XpcConnection(..)")
    }
}

impl Drop for XpcConnection {
    #[allow(unsafe_code, reason = "libxpc cancel and release (ADR 0012)")]
    fn drop(&mut self) {
        self.cancel();
        // SAFETY: `self` owns one reference to a live connection, resumed before it was handed
        // out (libxpc forbids releasing a suspended connection).
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { xpc_release(self.ptr.as_ptr()) }
    }
}

impl FrameTransport for XpcConnection {
    fn send(&self, frame: &[u8]) -> Result<(), LinkClosed> {
        send_on(self.ptr.as_ptr(), &self.cancelled, frame)
    }

    fn cancel(&self) {
        cancel_on(self.ptr.as_ptr(), &self.cancelled);
    }
}

/// A connection seen from inside its own event handler (libxpc keeps it alive while the handler
/// runs); sends and cancels like [`XpcConnection`] without owning a reference.
pub struct XpcConnRef<'a> {
    ptr: XpcObj,
    cancelled: &'a AtomicBool,
}

impl XpcConnRef<'_> {
    /// Sends one frame (see [`FrameTransport::send`]).
    ///
    /// # Errors
    /// [`LinkClosed`] once cancelled.
    pub fn send(&self, frame: &[u8]) -> Result<(), LinkClosed> {
        send_on(self.ptr, self.cancelled, frame)
    }

    /// Cancels the connection.
    pub fn cancel(&self) {
        cancel_on(self.ptr, self.cancelled);
    }
}

#[allow(unsafe_code, reason = "libxpc message calls (ADR 0012)")]
fn send_on(conn: XpcObj, cancelled: &AtomicBool, frame: &[u8]) -> Result<(), LinkClosed> {
    if cancelled.load(Ordering::Acquire) {
        return Err(LinkClosed);
    }
    // SAFETY: returns a new empty dictionary (+1), owned by `dict`.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let dict = XpcObject::from_owned(unsafe { xpc_dictionary_create_empty() }).ok_or(LinkClosed)?;
    // SAFETY: `dict` is a live dictionary, the key a C string, `frame` valid for its length
    // (libxpc copies the bytes); `conn` is live (owned by the caller or inside its handler).
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        xpc_dictionary_set_data(
            dict.as_ptr(),
            DATA_KEY_C.as_ptr(),
            frame.as_ptr().cast(),
            frame.len(),
        );
        xpc_connection_send_message(conn, dict.as_ptr());
    }
    Ok(())
}

/// Marks `conn` cancelled (later sends fail at once), then cancels it behind a send barrier, so
/// the frames sent before (a closing `Error` reply) still go out first.
#[allow(unsafe_code, reason = "libxpc barrier and cancel (ADR 0012)")]
fn cancel_on(conn: XpcObj, cancelled: &AtomicBool) {
    if cancelled.swap(true, Ordering::AcqRel) {
        return;
    }
    // SAFETY: `conn` is live (owned by the caller or inside its handler); the barrier block owns
    // the extra reference taken here and drops it after the one cancel.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let raw = unsafe { xpc_retain(conn) } as usize;
    let barrier = RcBlock::new(move || {
        // SAFETY: the reference retained above keeps the connection alive; libxpc runs the
        // barrier once.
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

/// The address of an exported libxpc constant.
macro_rules! global {
    ($name:ident) => {
        // Only the address of the exported constant is taken; it is never read.
        (&raw const $name).cast::<c_void>()
    };
}

/// The kind of an error object (closed list: the three named errors; any other → `Other`).
#[allow(unsafe_code, reason = "reads libxpc constants' addresses (ADR 0012)")]
fn error_kind(object: XpcObj) -> XpcErrorKind {
    let p = object.cast_const().cast::<c_void>();
    if p == global!(_xpc_error_connection_interrupted) {
        XpcErrorKind::Interrupted
    } else if p == global!(_xpc_error_connection_invalid) {
        XpcErrorKind::Invalid
    } else if p == global!(_xpc_error_peer_code_signing_requirement) {
        XpcErrorKind::PeerRequirement
    } else {
        XpcErrorKind::Other
    }
}

/// Reads one received object (closed list by type): error → [`Inbound::Error`] of its kind;
/// dictionary → [`Inbound::Message`] with the sender's euid from the message's own audit token
/// and its key count and `data` value; any other type → [`Inbound::NotDictionary`].
#[allow(unsafe_code, reason = "libxpc reads of a received object (ADR 0012)")]
pub fn view(object: &XpcObjectRef) -> Inbound<'_> {
    let obj = object.0;
    // SAFETY: `obj` is a live object for the borrow's lifetime.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let ty = unsafe { xpc_get_type(obj) };
    if ty == global!(_xpc_type_error) {
        return Inbound::Error(error_kind(obj));
    }
    if ty != global!(_xpc_type_dictionary) {
        return Inbound::NotDictionary;
    }
    let mut token = AuditToken { val: [0; 8] };
    // SAFETY: `obj` is a received dictionary (type checked above); `token` is writable.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let (keys, value, sender_euid) = unsafe {
        xpc_dictionary_get_audit_token(obj, &raw mut token);
        (
            xpc_dictionary_get_count(obj),
            xpc_dictionary_get_value(obj, DATA_KEY_C.as_ptr()),
            audit_token_to_euid(token),
        )
    };
    let data = if value.is_null() {
        DataView::Missing
    // SAFETY: `value` is a live object owned by the dictionary.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    } else if unsafe { xpc_get_type(value) } != global!(_xpc_type_data) {
        DataView::NotData
    } else {
        // SAFETY: `value` is a data object owned by the dictionary, which outlives `'a`; its
        // bytes are immutable and `len` long (a null pointer only for 0 bytes).
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let bytes = unsafe {
            let len = xpc_data_get_length(value);
            let ptr = xpc_data_get_bytes_ptr(value).cast::<u8>();
            if ptr.is_null() || len == 0 {
                &[][..]
            } else {
                std::slice::from_raw_parts(ptr, len)
            }
        };
        DataView::Bytes(bytes)
    };
    Inbound::Message {
        sender_euid,
        envelope: EnvelopeView::Dictionary { keys, data },
    }
}

/// A received object, borrowed for one handler call.
pub struct XpcObjectRef(XpcObj);

/// Where a listener listens.
pub enum ListenOn<'a> {
    /// The launchd-registered Mach service `name`.
    Service(&'a MachServiceName),
    /// Test only: an anonymous listener reached through its endpoint.
    #[cfg(test)]
    Anonymous,
}

/// A new peer connection, its requirement already set, not yet resumed.
pub struct NewPeer {
    ptr: NonNull<c_void>,
}

// SAFETY: as for `XpcConnection`.
#[allow(unsafe_code, reason = "libxpc connections are thread-safe (ADR 0012)")]
unsafe impl Send for NewPeer {}

impl Drop for NewPeer {
    fn drop(&mut self) {
        discard_suspended(self.ptr.as_ptr());
    }
}

impl NewPeer {
    /// Sets `handler` as the connection's event handler on the Helper's queue, resumes it and
    /// returns it. `handler` gets each event with a [`XpcConnRef`] to send on or cancel it.
    #[allow(unsafe_code, reason = "libxpc handler and resume (ADR 0012)")]
    pub fn serve(
        self,
        handler: impl Fn(&XpcConnRef<'_>, Inbound<'_>) + Send + Sync + 'static,
    ) -> XpcConnection {
        let ptr = self.ptr;
        std::mem::forget(self);
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancelled);
        let raw = ptr.as_ptr() as usize;
        let block = RcBlock::new(move |event: XpcObj| {
            let conn = XpcConnRef {
                ptr: raw as XpcObj,
                cancelled: &flag,
            };
            let object = XpcObjectRef(event);
            handler(&conn, view(&object));
        });
        // SAFETY: `ptr` is a live, suspended peer connection this value owns; libxpc copies the
        // block; the handler holds the connection pointer unretained, valid while libxpc runs
        // it (no reference cycle); resumed once.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            xpc_connection_set_target_queue(ptr.as_ptr(), queue());
            xpc_connection_set_event_handler(ptr.as_ptr(), &block);
            xpc_connection_resume(ptr.as_ptr());
        }
        XpcConnection { ptr, cancelled }
    }
}

/// Cancels and releases a suspended connection: libxpc needs a handler and a resume first.
#[allow(unsafe_code, reason = "libxpc cancel, resume and release (ADR 0012)")]
fn discard_suspended(conn: XpcObj) {
    let block = RcBlock::new(|_: XpcObj| {});
    // SAFETY: `conn` is a live suspended connection this function owns (+1): a no-op handler,
    // cancel, then resume (so it is never released suspended), then release.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        xpc_connection_set_event_handler(conn, &block);
        xpc_connection_cancel(conn);
        xpc_connection_resume(conn);
        xpc_release(conn);
    }
}

/// Sets `requirement` on `conn` (`xpc_connection_set_peer_code_signing_requirement`).
///
/// # Errors
/// libxpc's non-zero status (it serves the connection unchecked unless the caller acts on it).
#[allow(unsafe_code, reason = "libxpc requirement call (ADR 0012)")]
fn set_requirement(conn: XpcObj, requirement: &CStr) -> Result<(), i32> {
    // SAFETY: `conn` is a live suspended connection; `requirement` a valid C string.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    match unsafe { xpc_connection_set_peer_code_signing_requirement(conn, requirement.as_ptr()) } {
        0 => Ok(()),
        rc => Err(rc),
    }
}

/// Tries `requirement` once on a throwaway connection (D3, at start-up).
///
/// # Errors
/// libxpc's non-zero status.
#[allow(unsafe_code, reason = "libxpc throwaway connection (ADR 0012)")]
pub fn check_requirement(requirement: &CStr) -> Result<(), i32> {
    // SAFETY: a client connection object to an unregistered name; never resumed before
    // `discard_suspended`, never sent on.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let conn = unsafe {
        xpc_connection_create_mach_service(c"ocui.requirement-check".as_ptr(), queue(), 0)
    };
    if conn.is_null() {
        return Err(-1);
    }
    let result = set_requirement(conn, requirement);
    discard_suspended(conn);
    result
}

/// A running listener; `Drop` stops and releases it.
pub struct Listener {
    ptr: NonNull<c_void>,
    stopped: Arc<AtomicBool>,
    #[cfg(test)]
    endpoint: Option<XpcObject>,
}

// SAFETY: as for `XpcConnection`.
#[allow(unsafe_code, reason = "libxpc connections are thread-safe (ADR 0012)")]
unsafe impl Send for Listener {}
// SAFETY: as above.
#[allow(unsafe_code, reason = "libxpc connections are thread-safe (ADR 0012)")]
unsafe impl Sync for Listener {}

impl Drop for Listener {
    #[allow(unsafe_code, reason = "libxpc release (ADR 0012)")]
    fn drop(&mut self) {
        self.stop();
        // SAFETY: `self` owns one reference to the resumed listener.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { xpc_release(self.ptr.as_ptr()) }
    }
}

impl std::fmt::Debug for Listener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Listener(..)")
    }
}

impl Listener {
    /// Starts a listener on `on`. For each new peer connection: when `requirement` is `Some`, it
    /// is set before the connection is resumed; a non-zero status cancels that connection
    /// unserved (logged `peer_rejected check="requirement_invalid"`); else `on_peer` gets it
    /// (and must [`NewPeer::serve`] it or drop it). `on_error` gets every listener error kind
    /// (`Invalid` when the name is not available from launchd) until the listener is dropped.
    #[allow(unsafe_code, reason = "libxpc listener (ADR 0012)")]
    pub fn start(
        on: &ListenOn<'_>,
        requirement: Option<CString>,
        on_peer: impl Fn(NewPeer) + Send + Sync + 'static,
        on_error: impl Fn(XpcErrorKind) + Send + Sync + 'static,
    ) -> Listener {
        let ptr = match on {
            ListenOn::Service(name) => {
                let c = CString::new(name.as_str()).unwrap_or_default();
                // SAFETY: `c` is a valid C string (libxpc copies it); the queue lives forever.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                unsafe {
                    xpc_connection_create_mach_service(c.as_ptr(), queue(), MACH_SERVICE_LISTENER)
                }
            }
            #[cfg(test)]
            // SAFETY: a null name makes an anonymous listener.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            ListenOn::Anonymous => unsafe { xpc_connection_create(std::ptr::null(), queue()) },
        };
        let ptr = NonNull::new(ptr).unwrap_or_else(|| {
            // libxpc documents both calls as never returning NULL; keep a valid object anyway.
            std::process::abort()
        });
        let cancelled = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&cancelled);
        let block = RcBlock::new(move |event: XpcObj| {
            // SAFETY: `event` is live for the call.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let ty = unsafe { xpc_get_type(event) };
            if ty == global!(_xpc_type_connection) {
                // SAFETY: libxpc passes the new connection at +0; retain to own it.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                let peer = unsafe { xpc_retain(event) };
                if let Some(req) = &requirement
                    && let Err(rc) = set_requirement(peer, req)
                {
                    tracing::warn!(
                        event = "peer_rejected",
                        check = "requirement_invalid",
                        status = rc
                    );
                    discard_suspended(peer);
                    return;
                }
                if let Some(ptr) = NonNull::new(peer) {
                    on_peer(NewPeer { ptr });
                }
            } else if !stopped.load(Ordering::Acquire) {
                let kind = if ty == global!(_xpc_type_error) {
                    error_kind(event)
                } else {
                    XpcErrorKind::Other
                };
                on_error(kind);
            }
        });
        // SAFETY: `ptr` is a live suspended listener; libxpc copies the block; resumed once.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            xpc_connection_set_event_handler(ptr.as_ptr(), &block);
            xpc_connection_resume(ptr.as_ptr());
        }
        #[cfg(test)]
        let endpoint = match on {
            ListenOn::Anonymous => {
                // SAFETY: `ptr` is a live anonymous listener; returns +1.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                XpcObject::from_owned(unsafe { xpc_endpoint_create(ptr.as_ptr()) })
            }
            ListenOn::Service(_) => None,
        };
        Listener {
            ptr,
            stopped: cancelled,
            #[cfg(test)]
            endpoint,
        }
    }

    /// Stops the listener (its error handler is not called again). Idempotent.
    #[allow(unsafe_code, reason = "libxpc cancel (ADR 0012)")]
    pub fn stop(&self) {
        if !self.stopped.swap(true, Ordering::AcqRel) {
            // SAFETY: `ptr` is the live listener; cancelled once.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe { xpc_connection_cancel(self.ptr.as_ptr()) }
        }
    }
}

#[cfg(test)]
pub mod test_client {
    //! Test-only XPC clients of an anonymous [`Listener`] in the same process.

    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    /// What a test client received.
    #[derive(Debug, PartialEq, Eq)]
    pub enum Got {
        /// A `{data}` dictionary's bytes.
        Frame(Vec<u8>),
        /// Another object.
        Other,
        /// An error of this kind.
        Error(XpcErrorKind),
    }

    /// A client connection from a listener's endpoint.
    pub struct TestClient {
        conn: XpcConnection,
        rx: std::sync::Mutex<mpsc::Receiver<Got>>,
    }

    /// The shapes a test sends (closed list).
    pub enum Shape<'a> {
        /// `{data: bytes}`.
        Data(&'a [u8]),
        /// `{}`.
        Empty,
        /// `{data: bytes, x: "y"}`.
        DataAndExtra(&'a [u8]),
        /// `{x: bytes}`.
        OtherKey(&'a [u8]),
        /// `{data: "string"}`.
        DataString,
        /// `{data: 7}`.
        DataInt,
    }

    impl Listener {
        /// A new client of this anonymous listener.
        pub fn client(&self) -> TestClient {
            let endpoint = self.endpoint.as_ref().map(XpcObject::as_ptr);
            TestClient::from_endpoint(endpoint.unwrap_or(std::ptr::null_mut()))
        }
    }

    impl TestClient {
        #[allow(unsafe_code, reason = "test client (ADR 0012)")]
        fn from_endpoint(endpoint: XpcObj) -> TestClient {
            assert!(!endpoint.is_null(), "not an anonymous listener");
            // SAFETY: `endpoint` is a live endpoint; returns +1.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let ptr = unsafe { xpc_connection_create_from_endpoint(endpoint) };
            let ptr = NonNull::new(ptr).expect("a connection");
            let (tx, rx) = mpsc::channel();
            let tx = std::sync::Mutex::new(tx);
            let block = RcBlock::new(move |event: XpcObj| {
                let object = XpcObjectRef(event);
                let got = match view(&object) {
                    Inbound::Error(kind) => Got::Error(kind),
                    Inbound::Message {
                        envelope:
                            EnvelopeView::Dictionary {
                                keys: 1,
                                data: DataView::Bytes(b),
                            },
                        ..
                    } => Got::Frame(b.to_vec()),
                    _ => Got::Other,
                };
                let _ = tx.lock().map(|t| t.send(got));
            });
            // SAFETY: a live suspended connection; a private queue for the client side.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let q = dispatch_queue_create(c"helper.test-client".as_ptr(), std::ptr::null());
                xpc_connection_set_target_queue(ptr.as_ptr(), q);
                xpc_connection_set_event_handler(ptr.as_ptr(), &block);
                xpc_connection_resume(ptr.as_ptr());
            }
            TestClient {
                conn: XpcConnection {
                    ptr,
                    cancelled: Arc::new(AtomicBool::new(false)),
                },
                rx: std::sync::Mutex::new(rx),
            }
        }

        /// Sends one frame as `{data}`.
        pub fn send(&self, frame: &[u8]) {
            let _ = self.conn.send(frame);
        }

        /// Sends one hand-built dictionary.
        #[allow(unsafe_code, reason = "test client (ADR 0012)")]
        pub fn send_shape(&self, shape: &Shape<'_>) {
            // SAFETY: each call builds or fills a dictionary this function owns (+1 objects
            // released by `XpcObject`), then sends it on the live connection.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let dict = XpcObject::from_owned(xpc_dictionary_create_empty()).expect("dict");
                let data = |b: &[u8]| {
                    XpcObject::from_owned(xpc_data_create(b.as_ptr().cast(), b.len()))
                        .expect("data")
                };
                let set = |key: &CStr, v: &XpcObject| {
                    xpc_dictionary_set_value(dict.as_ptr(), key.as_ptr(), v.as_ptr());
                };
                match shape {
                    Shape::Data(b) => set(DATA_KEY_C, &data(b)),
                    Shape::Empty => {}
                    Shape::DataAndExtra(b) => {
                        set(DATA_KEY_C, &data(b));
                        let s = XpcObject::from_owned(xpc_string_create(c"y".as_ptr()))
                            .expect("string");
                        set(c"x", &s);
                    }
                    Shape::OtherKey(b) => set(c"x", &data(b)),
                    Shape::DataString => {
                        let s = XpcObject::from_owned(xpc_string_create(c"s".as_ptr()))
                            .expect("string");
                        set(DATA_KEY_C, &s);
                    }
                    Shape::DataInt => {
                        let i = XpcObject::from_owned(xpc_int64_create(7)).expect("int");
                        set(DATA_KEY_C, &i);
                    }
                }
                xpc_connection_send_message(self.conn.ptr.as_ptr(), dict.as_ptr());
            }
        }

        /// The next event within `wait`.
        pub fn recv(&self, wait: Duration) -> Option<Got> {
            self.rx.lock().ok()?.recv_timeout(wait).ok()
        }

        /// Cancels the client's connection.
        pub fn close(&self) {
            self.conn.cancel();
        }
    }

    /// [`view`] of an XPC string object (the "not a dictionary" shape no send call can produce).
    #[allow(unsafe_code, reason = "test object (ADR 0012)")]
    pub fn view_of_string() -> String {
        // SAFETY: a new string object (+1) owned by `obj`.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let raw = unsafe { xpc_string_create(c"x".as_ptr()) };
        let obj = XpcObject::from_owned(raw).expect("string");
        let r = XpcObjectRef(obj.as_ptr());
        format!("{:?}", view(&r))
    }

    /// An owned dictionary and a connection-shaped value, for the `Debug` test.
    #[allow(unsafe_code, reason = "test object (ADR 0012)")]
    pub fn debug_samples() -> (String, String) {
        // SAFETY: a new data object (+1) owned by `obj`.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let obj = XpcObject::from_owned(unsafe {
            xpc_data_create(b"PLANTED-SECRET-7f3a".as_ptr().cast(), 19)
        })
        .expect("data");
        let listener = Listener::start(&ListenOn::Anonymous, None, |_| {}, |_| {});
        let client = listener.client();
        (
            format!("{obj:?}"),
            format!("{:?} {listener:?}", client.conn),
        )
    }
}
