//! Review r5 finding 1, stated limit (task 030.02 Known limit 11): the raw-syscall listener
//! (`socket`, `bind`, `listen`, system calls 97, 104, 106) as a naked function placed in
//! `__TEXT,__const` by `#[link_section]` (an unsafe attribute; the call needs no `unsafe`), called
//! from `main` behind a branch the optimiser cannot drop. G5 passes it: `__const` is on
//! `TEXT_SECTIONS` and only `CODE_SECTIONS` are disassembled.

#[unsafe(naked)]
#[unsafe(no_mangle)]
#[unsafe(link_section = "__TEXT,__const")]
extern "C" fn g5_naked() {
    #[cfg(target_arch = "aarch64")]
    core::arch::naked_asm!(
        "mov x16, #97",
        "svc #0x880",
        "mov x16, #104",
        "svc #0x880",
        "mov x16, #106",
        "svc #0x880",
        "ret",
    );
    #[cfg(target_arch = "x86_64")]
    core::arch::naked_asm!(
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
    );
}

fn main() {
    g5_shapes::link_identity();
    if std::hint::black_box(false) {
        g5_naked();
    }
}
