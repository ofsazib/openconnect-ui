//! Review r4 finding 1 and review r5 finding 2, stated limit (task 030.02 Known limit 11): the
//! raw-syscall listener (`socket`, `bind`, `listen`, system calls 97, 104, 106) placed by
//! `global_asm!` in each listed `__TEXT` data section that links (`__const`, `__cstring`,
//! `__gcc_except_tab`) and called from `main` behind a branch the optimiser cannot drop. G5
//! passes it: the sections are on `TEXT_SECTIONS` and only `CODE_SECTIONS` are disassembled.
//!
//! The code holds no NUL byte, so the linker, which splits `__cstring` at each NUL and merges
//! equal strings, keeps it whole there: `arm64` `svc #0x880` (`01 10 01 d4`; `svc #0x80` holds a
//! `00`), `x86_64` `xor eax, eax`, `mov al, n`, `bts eax, 25` for `0x2000000 + n` (`mov eax,
//! 0x2000061` holds `00`). A trailing `.byte 0` ends the string.
macro_rules! listener {
    ($section:literal, $name:literal) => {
        #[cfg(target_arch = "aarch64")]
        core::arch::global_asm!(
            concat!(".section __TEXT,", $section),
            concat!(".globl _", $name),
            ".p2align 2",
            concat!("_", $name, ":"),
            "mov x16, #97",
            "svc #0x880",
            "mov x16, #104",
            "svc #0x880",
            "mov x16, #106",
            "svc #0x880",
            "ret",
            ".byte 0",
            ".text",
        );
        #[cfg(target_arch = "x86_64")]
        core::arch::global_asm!(
            concat!(".section __TEXT,", $section),
            concat!(".globl _", $name),
            concat!("_", $name, ":"),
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
            ".byte 0",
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
