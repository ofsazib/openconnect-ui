//! Review r3 finding 1, sibling rows: the other kernel-entry forms, behind a run-time branch.
//! arm64: `svc` with immediates other than `#0x80`, `hvc`, `smc`; x86_64: `sysenter` and
//! `int` with XNU's system-call vectors 0x80, 0x81, 0x82.
fn main() {
    g5_shapes::link_identity();
    if std::env::args_os().count() > 99 {
        // SAFETY: never reached in the test (no arguments are passed); the shape is what counts.
        unsafe {
            #[cfg(target_arch = "aarch64")]
            core::arch::asm!(
                "svc #0",
                "svc #0xffff",
                "hvc #0",
                "smc #0",
                options(nostack)
            );
            #[cfg(target_arch = "x86_64")]
            core::arch::asm!(
                "sysenter",
                "int 0x80",
                "int 0x81",
                "int 0x82",
                options(nostack)
            );
        }
    }
}
