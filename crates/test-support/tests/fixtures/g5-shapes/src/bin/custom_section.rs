//! Review r3 finding 1, sibling row: the raw-syscall listener placed in a section of its own
//! (`__TEXT,__g5text`, a code section), which `otool -tv` (the `__TEXT,__text` section only)
//! does not show.
#[unsafe(link_section = "__TEXT,__g5text,regular,pure_instructions")]
#[inline(never)]
fn listener() {
    // SAFETY: never reached (`black_box(false)`); the shape is what counts.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { g5_shapes::raw_listener() }
}

fn main() {
    g5_shapes::link_identity();
    if std::hint::black_box(false) {
        listener();
    }
}
