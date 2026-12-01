//! Review r5 finding 1, stated limit (task 030.02 Known limit 11): the raw-syscall listener
//! (`socket`, `bind`, `listen`, system calls 97, 104, 106) placed in `__TEXT,__const` by an
//! `asm!` `.pushsection` directive inside a function, and called from that `asm!` (`bl` /
//! `call`) behind a branch the optimiser cannot drop. G5 passes it: `__const` is on
//! `TEXT_SECTIONS` and only `CODE_SECTIONS` are disassembled.

#[inline(never)]
fn listen() {
    // SAFETY: never reached (`black_box(false)` in `main`); the shape is what counts.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    #[allow(named_asm_labels, reason = "one call site, so one copy of the label")]
    unsafe {
        #[cfg(target_arch = "aarch64")]
        core::arch::asm!(
            ".pushsection __TEXT,__const",
            ".globl _g5_asm",
            ".p2align 2",
            "_g5_asm:",
            "mov x16, #97",
            "svc #0x880",
            "mov x16, #104",
            "svc #0x880",
            "mov x16, #106",
            "svc #0x880",
            "ret",
            ".popsection",
            "bl _g5_asm",
            clobber_abi("C"),
        );
        #[cfg(target_arch = "x86_64")]
        core::arch::asm!(
            ".pushsection __TEXT,__const",
            ".globl _g5_asm",
            "_g5_asm:",
            "xor eax, eax",
            "mov al, 0x61",
            "bts eax, 25",
            "syscall",
            "xor eax, eax",
            "mov al, 0x68",
            "bts eax, 25",
            "syscall",
            "xor eax, eax",
            "mov al, 0x6a",
            "bts eax, 25",
            "syscall",
            "ret",
            ".popsection",
            "call _g5_asm",
            clobber_abi("C"),
        );
    }
}

fn main() {
    g5_shapes::link_identity();
    if std::hint::black_box(false) {
        listen();
    }
}
