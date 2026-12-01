//! Review r3 finding 1: a listener made of raw `socket` / `bind` / `listen` system calls by
//! inline assembly (`svc #0x80` on arm64, `syscall` on x86_64), behind a branch the optimiser
//! cannot drop.
fn main() {
    g5_shapes::link_identity();
    if std::hint::black_box(false) {
        // SAFETY: never reached (`black_box(false)`); the shape is what counts.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { g5_shapes::raw_listener() }
    }
}
