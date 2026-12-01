//! Review r4 finding 1, stated limit (task 030.02 Known limit 11): the raw-syscall listener
//! (`socket`, `bind`, `listen`, system calls 97, 104, 106) assembled by `global_asm!` into each
//! listed `__TEXT` data section that links (`__const`, `__cstring`, `__gcc_except_tab`) and
//! called from `main` behind a branch the optimiser cannot drop. G5 passes it: the sections are
//! on `TEXT_SECTIONS` and only `CODE_SECTIONS` are disassembled.
macro_rules! listener {
    ($section:literal, $name:literal) => {
        #[cfg(target_arch = "aarch64")]
        core::arch::global_asm!(
            concat!(".section __TEXT,", $section),
            concat!(".globl _", $name),
            ".p2align 2",
            concat!("_", $name, ":"),
            "mov x16, #97",
            "svc #0x80",
            "mov x16, #104",
            "svc #0x80",
            "mov x16, #106",
            "svc #0x80",
            "ret",
            ".text",
        );
        #[cfg(target_arch = "x86_64")]
        core::arch::global_asm!(
            concat!(".section __TEXT,", $section),
            concat!(".globl _", $name),
            concat!("_", $name, ":"),
            "mov eax, 0x2000061",
            "syscall",
            "mov eax, 0x2000068",
            "syscall",
            "mov eax, 0x200006a",
            "syscall",
            "ret",
            ".text",
        );
    };
}

listener!("__const", "g5_const");
listener!("__cstring", "g5_cstring");
listener!("__gcc_except_tab", "g5_except");

unsafe extern "C" {
    fn g5_const();
    fn g5_cstring();
    fn g5_except();
}

fn main() {
    g5_shapes::link_identity();
    if std::hint::black_box(false) {
        // SAFETY: never reached (`black_box(false)`); the shape is what counts.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            g5_const();
            g5_cstring();
            g5_except();
        }
    }
}
