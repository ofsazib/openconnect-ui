//! A test XPC client of the Helper's Mach service (task 030.01; dev-only, never bundled). The
//! cross-process tests run ad-hoc signed copies of it as stand-in peers.
//!
//! usage: `xpc-probe <mode> <service> [args…]`. Each frame is `{data: <4-byte length + JSON>}`;
//! each event it gets prints one line: `reply <type>` (`reply Error <code>` for an error),
//! `event interrupted`, `event invalid`, `event peer_rejected`, `event other`. Modes (closed
//! list; any other → exit 2):
//! - `ping <service>`: `Hello`, then `Ping` after the ack; exit 0 after `reply Pong`, else 1
//!   (5 s).
//! - `send <service> <json>…`: `Hello`, then each JSON request after the previous reply; exit 0
//!   when every request got a reply, else 1.
//! - `listen <service> <secs>`: `Hello`, `Subscribe`, prints every reply for `secs` seconds,
//!   exit 0.
//! - `send-then-exec <service> <n> <program> [args…]`: sends `n` × `Hello` (one connection),
//!   waits until libxpc has sent them (a send barrier), then `execv`s `program`.
//! - `fork-send <service>`: `Hello`, `Ping` → `reply Pong`; then forks; the child prints
//!   `child start`, sends `Ping` on the inherited connection and prints `child reply` if the
//!   handler saw anything within 2 s, else `child none`; the parent prints `child status <wait
//!   status>` (libxpc traps a forked child that uses the connection: status 5, SIGTRAP).
//! - `fork-listen <service> <secs>`: `Hello`, `Subscribe`; after the first reply forks; the
//!   child prints `child start`, then `child reply` if the handler saw an event within `secs`,
//!   else `child none`; the parent prints its own replies for `secs` seconds, then
//!   `child status <wait status>`.
//! - `exec-done`: prints `exec-done`, exit 0.
//! - `pipe <service>` (task 030.02, the Helper tests' client): each stdin line is one message,
//!   its `data` bytes in hex (`0-9a-fA-F`, even length; an empty line sends an empty `data`);
//!   any other line prints `error bad-hex` and exits 2; stdin's end exits 0 (the connection ends
//!   with the process). Each reply dictionary with a `data` value prints `frame <hex>`, one
//!   without prints `reply Malformed`, each error event `event <kind>`.
//!
//! The only `unsafe` in `ocui-test-support` (its lint level is `deny`; ADR 0012 lists this
//! dev-only probe); each block makes one libxpc / libdispatch / libc call.

#![allow(
    clippy::print_stdout,
    reason = "the probe's output is its stdout lines"
)]

use std::ffi::{CString, c_char, c_int, c_void};
use std::io::Write as _;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use block2::{Block, RcBlock};

type XpcObj = *mut c_void;

#[allow(
    unsafe_code,
    reason = "libxpc / libc declarations of the dev-only probe (ADR 0012)"
)]
unsafe extern "C" {
    static _xpc_type_dictionary: u8;
    static _xpc_type_data: u8;
    static _xpc_type_error: u8;
    static _xpc_error_connection_interrupted: u8;
    static _xpc_error_connection_invalid: u8;
    static _xpc_error_peer_code_signing_requirement: u8;
    fn xpc_get_type(object: XpcObj) -> *const c_void;
    fn xpc_connection_create_mach_service(name: *const c_char, q: *mut c_void, f: u64) -> XpcObj;
    fn xpc_connection_set_event_handler(c: XpcObj, handler: &Block<dyn Fn(XpcObj)>);
    fn xpc_connection_set_target_queue(c: XpcObj, q: *mut c_void);
    fn xpc_connection_resume(c: XpcObj);
    fn xpc_connection_send_message(c: XpcObj, m: XpcObj);
    fn xpc_connection_send_barrier(c: XpcObj, barrier: &Block<dyn Fn()>);
    fn xpc_dictionary_create_empty() -> XpcObj;
    fn xpc_dictionary_set_data(d: XpcObj, k: *const c_char, b: *const c_void, l: usize);
    fn xpc_dictionary_get_value(d: XpcObj, k: *const c_char) -> XpcObj;
    fn xpc_data_get_bytes_ptr(d: XpcObj) -> *const c_void;
    fn xpc_data_get_length(d: XpcObj) -> usize;
    fn xpc_release(o: XpcObj);
    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut c_void;
    fn fork() -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn execv(path: *const c_char, argv: *const *const c_char) -> c_int;
    fn _exit(code: c_int) -> !;
}

macro_rules! global {
    ($name:ident) => {
        (&raw const $name).cast::<c_void>()
    };
}

/// What the handler saw (closed list).
enum Got {
    /// A reply dictionary's whole `data` value.
    Frame(Vec<u8>),
    /// A reply dictionary without a `data` value.
    Reply(String),
    Event(&'static str),
}

/// The reply's `type` (and `code` for an error) from its JSON body; `Malformed` when absent.
fn describe(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let field = |key: &str| {
        let pat = format!("\"{key}\":\"");
        text.find(&pat).map(|i| {
            let rest = &text[i + pat.len()..];
            rest[..rest.find('"').unwrap_or(rest.len())].to_owned()
        })
    };
    match (field("type"), field("code")) {
        (Some(t), Some(c)) if t == "Error" => format!("Error {c}"),
        (Some(t), _) => t,
        (None, _) => "Malformed".to_owned(),
    }
}

struct Conn {
    ptr: XpcObj,
    rx: Mutex<mpsc::Receiver<Got>>,
}

#[allow(unsafe_code, reason = "dev-only probe: libxpc client (ADR 0012)")]
fn connect(service: &str) -> Conn {
    let name = CString::new(service).unwrap_or_default();
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let block = RcBlock::new(move |event: XpcObj| {
        // SAFETY: `event` is live for the call; reads only.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let got = unsafe {
            let ty = xpc_get_type(event);
            if ty == global!(_xpc_type_error) {
                let p = event.cast_const().cast::<c_void>();
                Got::Event(if p == global!(_xpc_error_connection_interrupted) {
                    "interrupted"
                } else if p == global!(_xpc_error_connection_invalid) {
                    "invalid"
                } else if p == global!(_xpc_error_peer_code_signing_requirement) {
                    "peer_rejected"
                } else {
                    "other"
                })
            } else if ty == global!(_xpc_type_dictionary) {
                let v = xpc_dictionary_get_value(event, c"data".as_ptr());
                if v.is_null() || xpc_get_type(v) != global!(_xpc_type_data) {
                    Got::Reply("Malformed".to_owned())
                } else {
                    let len = xpc_data_get_length(v);
                    let ptr = xpc_data_get_bytes_ptr(v).cast::<u8>();
                    let bytes = if ptr.is_null() {
                        &[][..]
                    } else {
                        std::slice::from_raw_parts(ptr, len)
                    };
                    Got::Frame(bytes.to_vec())
                }
            } else {
                Got::Event("other")
            }
        };
        EVENTS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Ok(t) = tx.lock() {
            let _ = t.send(got);
        }
    });
    // SAFETY: a client connection to `name` (copied) on a private queue; handler set, resumed
    // once; never released (the probe exits).
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let ptr = unsafe {
        let q = dispatch_queue_create(c"xpc-probe".as_ptr(), std::ptr::null());
        let c = xpc_connection_create_mach_service(name.as_ptr(), q, 0);
        xpc_connection_set_target_queue(c, q);
        xpc_connection_set_event_handler(c, &block);
        xpc_connection_resume(c);
        c
    };
    Conn {
        ptr,
        rx: Mutex::new(rx),
    }
}

impl Conn {
    fn send_json(&self, json: &str) {
        let mut frame = u32::try_from(json.len())
            .unwrap_or(0)
            .to_be_bytes()
            .to_vec();
        frame.extend_from_slice(json.as_bytes());
        self.send_frame(&frame);
    }

    /// Sends `frame` as one message's `data` value.
    #[allow(unsafe_code, reason = "dev-only probe: libxpc send (ADR 0012)")]
    fn send_frame(&self, frame: &[u8]) {
        // SAFETY: a new dictionary (+1) filled with a copy of `frame`, sent, released.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let d = xpc_dictionary_create_empty();
            xpc_dictionary_set_data(d, c"data".as_ptr(), frame.as_ptr().cast(), frame.len());
            xpc_connection_send_message(self.ptr, d);
            xpc_release(d);
        }
    }

    /// Waits until libxpc has sent every message sent before.
    #[allow(unsafe_code, reason = "dev-only probe: libxpc barrier (ADR 0012)")]
    fn flush(&self) {
        let (tx, rx) = mpsc::channel::<()>();
        let tx = Mutex::new(tx);
        let barrier = RcBlock::new(move || {
            if let Ok(t) = tx.lock() {
                let _ = t.send(());
            }
        });
        // SAFETY: the connection is live; libxpc copies the block.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { xpc_connection_send_barrier(self.ptr, &barrier) };
        let _ = rx.recv_timeout(Duration::from_secs(5));
    }

    /// The next event within `wait`, printed.
    fn next(&self, wait: Duration) -> Option<String> {
        let got = self.rx.lock().ok()?.recv_timeout(wait).ok()?;
        let line = match got {
            Got::Frame(bytes) => format!("reply {}", describe(bytes.get(4..).unwrap_or_default())),
            Got::Reply(t) => format!("reply {t}"),
            Got::Event(e) => format!("event {e}"),
        };
        println!("{line}");
        let _ = std::io::stdout().flush();
        Some(line)
    }
}

const HELLO: &str = r#"{"type":"Hello","protocol_version":2}"#;
const WAIT: Duration = Duration::from_secs(5);

fn exit(code: i32) -> ! {
    let _ = std::io::stdout().flush();
    std::process::exit(code)
}

fn ping(service: &str) -> i32 {
    let c = connect(service);
    c.send_json(HELLO);
    if c.next(WAIT).as_deref() != Some("reply Hello") {
        return 1;
    }
    c.send_json(r#"{"type":"Ping"}"#);
    i32::from(c.next(WAIT).as_deref() != Some("reply Pong"))
}

fn send(service: &str, requests: &[String]) -> i32 {
    let c = connect(service);
    c.send_json(HELLO);
    if c.next(WAIT).as_deref() != Some("reply Hello") {
        return 1;
    }
    for r in requests {
        c.send_json(r);
        match c.next(Duration::from_secs(20)) {
            Some(l) if l.starts_with("reply ") => {}
            _ => return 1,
        }
    }
    0
}

fn listen(service: &str, secs: u64) -> i32 {
    let c = connect(service);
    c.send_json(HELLO);
    if c.next(WAIT).as_deref() != Some("reply Hello") {
        return 1;
    }
    c.send_json(r#"{"type":"Subscribe"}"#);
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        let _ = c.next(end.saturating_duration_since(Instant::now()));
    }
    0
}

#[allow(unsafe_code, reason = "dev-only probe: execv (ADR 0012)")]
fn send_then_exec(service: &str, n: usize, program: &str, args: &[String]) -> i32 {
    let c = connect(service);
    for _ in 0..n {
        c.send_json(HELLO);
    }
    c.flush();
    let exe = CString::new(program).unwrap_or_default();
    let owned: Vec<CString> = std::iter::once(program.to_owned())
        .chain(args.iter().cloned())
        .map(|a| CString::new(a).unwrap_or_default())
        .collect();
    let mut c_argv: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
    c_argv.push(std::ptr::null());
    // SAFETY: `exe` and `c_argv` (NULL-terminated) are valid C strings for the call.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { execv(exe.as_ptr(), c_argv.as_ptr()) };
    println!("exec-failed");
    1
}

/// Events the handler saw (any kind), read by a forked child without a lock.
static EVENTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Forks; the child prints `child start`, sends `child_send` (when `Some`), sleeps `secs` and
/// prints `child reply` when the handler counted an event meanwhile, else `child none`, then
/// `_exit(0)`. The parent returns the child's pid.
#[allow(unsafe_code, reason = "dev-only probe: fork and _exit (ADR 0012)")]
fn fork_child(c: &Conn, child_send: Option<&str>, secs: u64) -> c_int {
    // SAFETY: fork(); the child only sends on the inherited connection, sleeps, reads an atomic,
    // prints and calls `_exit`.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let pid = unsafe { fork() };
    if pid == 0 {
        println!("child start");
        let _ = std::io::stdout().flush();
        let before = EVENTS.load(std::sync::atomic::Ordering::SeqCst);
        if let Some(json) = child_send {
            c.send_json(json);
        }
        std::thread::sleep(Duration::from_secs(secs));
        if EVENTS.load(std::sync::atomic::Ordering::SeqCst) == before {
            println!("child none");
        } else {
            println!("child reply");
        }
        let _ = std::io::stdout().flush();
        // SAFETY: ends the child without running the parent's exit handlers.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { _exit(0) }
    }
    pid
}

/// Waits for the child and prints `child status <raw wait status>`.
#[allow(unsafe_code, reason = "dev-only probe: waitpid (ADR 0012)")]
fn wait_child(pid: c_int) {
    let mut status = 0;
    // SAFETY: waits for the child this process forked.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { waitpid(pid, &raw mut status, 0) };
    println!("child status {status}");
}

fn fork_send(service: &str) -> i32 {
    let c = connect(service);
    c.send_json(HELLO);
    if c.next(WAIT).as_deref() != Some("reply Hello") {
        return 1;
    }
    c.send_json(r#"{"type":"Ping"}"#);
    if c.next(WAIT).as_deref() != Some("reply Pong") {
        return 1;
    }
    let _ = std::io::stdout().flush();
    let pid = fork_child(&c, Some(r#"{"type":"Ping"}"#), 2);
    wait_child(pid);
    0
}

fn fork_listen(service: &str, secs: u64) -> i32 {
    let c = connect(service);
    c.send_json(HELLO);
    if c.next(WAIT).as_deref() != Some("reply Hello") {
        return 1;
    }
    c.send_json(r#"{"type":"Subscribe"}"#);
    if c.next(WAIT).is_none() {
        return 1;
    }
    let _ = std::io::stdout().flush();
    let pid = fork_child(&c, None, secs);
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        let _ = c.next(end.saturating_duration_since(Instant::now()));
    }
    wait_child(pid);
    0
}

/// `text` as bytes: an even number of hex digits (either case); `None` for anything else.
fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    digits
        .chunks(2)
        .map(|pair| {
            let hi = char::from(pair[0]).to_digit(16)?;
            let lo = char::from(pair[1]).to_digit(16)?;
            u8::try_from(hi * 16 + lo).ok()
        })
        .collect()
}

/// `bytes` as lower-case hex.
fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// The `pipe` mode (see the module docs).
fn pipe(service: &str) -> i32 {
    let c = connect(service);
    let rx = match c.rx.lock() {
        Ok(mut guard) => std::mem::replace(&mut *guard, mpsc::channel().1),
        Err(_) => return 1,
    };
    std::thread::spawn(move || {
        while let Ok(got) = rx.recv() {
            let line = match got {
                Got::Frame(bytes) => format!("frame {}", to_hex(&bytes)),
                Got::Reply(t) => format!("reply {t}"),
                Got::Event(e) => format!("event {e}"),
            };
            println!("{line}");
            let _ = std::io::stdout().flush();
        }
    });
    let mut line = String::new();
    loop {
        line.clear();
        match std::io::stdin().read_line(&mut line) {
            Ok(0) | Err(_) => return 0,
            Ok(_) => {}
        }
        let Some(bytes) = from_hex(line.trim_end_matches(['\n', '\r'])) else {
            println!("error bad-hex");
            return 2;
        };
        c.send_frame(&bytes);
    }
}

pub(super) fn main() {
    // The probe's mode and service from its own argv (a test client), not a security decision.
    // nosemgrep: rust.lang.security.args.args
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.as_slice() {
        [m] if m == "exec-done" => {
            println!("exec-done");
            0
        }
        [m, s] if m == "ping" => ping(s),
        [m, s, rest @ ..] if m == "send" => send(s, rest),
        [m, s, secs] if m == "listen" => listen(s, secs.parse().unwrap_or(1)),
        [m, s, n, program, rest @ ..] if m == "send-then-exec" => {
            send_then_exec(s, n.parse().unwrap_or(1), program, rest)
        }
        [m, s] if m == "fork-send" => fork_send(s),
        [m, s] if m == "pipe" => pipe(s),
        [m, s, secs] if m == "fork-listen" => fork_listen(s, secs.parse().unwrap_or(1)),
        _ => {
            eprintln!("usage: xpc-probe <mode> <service> [args…] (see the source)");
            2
        }
    };
    exit(code);
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use super::{from_hex, to_hex};

    /// T11 (task 030.02): the pipe mode's hex codec, refused shapes included.
    #[test]
    fn hex_codec_table() {
        assert_eq!(from_hex(""), Some(vec![]));
        assert_eq!(from_hex("0aFf"), Some(vec![0x0a, 0xff]));
        for bad in ["0", "zz", "0g", " 00", "00 ", "+1"] {
            assert_eq!(from_hex(bad), None, "{bad:?}");
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(from_hex(&to_hex(&all)).unwrap(), all);
    }
}
