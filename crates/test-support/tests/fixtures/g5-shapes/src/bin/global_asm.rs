//! Review r3 finding 1, sibling row: a raw system call in module-level assembly
//! (`global_asm!`), called behind a run-time branch.
#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(
    ".globl _g5_raw",
    ".p2align 2",
    "_g5_raw:",
    "mov x16, #97",
    "svc #0x80",
    "ret",
);
#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    ".globl _g5_raw",
    "_g5_raw:",
    "mov eax, 0x2000061",
    "syscall",
    "ret",
);

unsafe extern "C" {
    fn g5_raw();
}

fn main() {
    g5_shapes::link_identity();
    if std::env::args_os().count() > 99 {
        // SAFETY: never reached in the test; the shape is what counts.
        unsafe { g5_raw() }
    }
}
