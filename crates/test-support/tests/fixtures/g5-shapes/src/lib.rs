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

/// One raw system call `n` with three arguments, through the kernel-entry instruction of the
/// architecture (`svc #0x80`, number in `x16`, on arm64; `syscall`, number `0x2000000 + n` in
/// `rax`, on x86_64): no libSystem import.
///
/// # Safety
///
/// Issues the system call as given.
#[cfg(target_arch = "aarch64")]
pub unsafe fn raw_syscall(n: u64, a: u64, b: u64, c: u64) -> u64 {
    let ret: u64;
    // SAFETY: the caller's contract; the asm touches only the named registers.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        core::arch::asm!(
            "svc #0x80",
            inout("x16") n => _,
            inout("x0") a => ret,
            in("x1") b,
            in("x2") c,
            options(nostack),
        );
    }
    ret
}

/// See the aarch64 twin.
///
/// # Safety
///
/// Issues the system call as given.
#[cfg(target_arch = "x86_64")]
pub unsafe fn raw_syscall(n: u64, a: u64, b: u64, c: u64) -> u64 {
    let ret: u64;
    // SAFETY: the caller's contract; the asm touches only the named registers.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        core::arch::asm!(
            "syscall",
            inout("rax") 0x0200_0000 + n => ret,
            in("rdi") a,
            in("rsi") b,
            in("rdx") c,
            out("rcx") _,
            out("r11") _,
            options(nostack),
        );
    }
    ret
}

/// Review r3 finding 1: `socket(AF_INET, SOCK_STREAM, 0)`, `bind` and `listen` (system calls
/// 97, 104, 106) issued by [`raw_syscall`], never through an import.
///
/// # Safety
///
/// Opens, binds and listens on a socket when called.
pub unsafe fn raw_listener() {
    // SAFETY: the caller's contract.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        let fd = raw_syscall(97, 2, 1, 0);
        raw_syscall(104, fd, 0, 16);
        raw_syscall(106, fd, 1, 0);
    }
}
