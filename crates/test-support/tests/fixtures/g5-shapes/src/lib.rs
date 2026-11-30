//! The Helper's identity import, linked into each fixture binary.

use std::ffi::{c_char, c_void};

unsafe extern "C" {
    fn xpc_connection_create_mach_service(
        name: *const c_char,
        queue: *mut c_void,
        flags: u64,
    ) -> *mut c_void;
}

/// Links `xpc_connection_create_mach_service` (never calls it).
pub fn link_identity() {
    std::hint::black_box(
        xpc_connection_create_mach_service
            as unsafe extern "C" fn(*const c_char, *mut c_void, u64) -> *mut c_void,
    );
}

/// A TCP listener and a Unix listener (linked by the callers through `black_box`, never called).
pub fn listen() {
    let _ = std::net::TcpListener::bind("127.0.0.1:0");
    let _ = std::os::unix::net::UnixListener::bind("/nonexistent/zz");
}
