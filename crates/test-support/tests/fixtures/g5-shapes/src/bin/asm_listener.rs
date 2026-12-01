//! Review r3 finding 1: a listener made of raw `socket` / `bind` / `listen` system calls by
//! inline assembly (`svc #0x80` on arm64, `syscall` on x86_64), behind a run-time branch.
fn main() {
    g5_shapes::link_identity();
    if std::env::args_os().count() > 99 {
        // SAFETY: never reached in the test (no arguments are passed); the shape is what counts.
        unsafe { g5_shapes::raw_listener() }
    }
}
