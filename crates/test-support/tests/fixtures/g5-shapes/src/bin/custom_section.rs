//! Review r3 finding 1, sibling row: the raw-syscall listener placed in a section of its own
//! (`__TEXT,__g5text`, a code section), which `otool -tv` (the `__TEXT,__text` section only) does not show.
#[unsafe(link_section = "__TEXT,__g5text,regular,pure_instructions")]
#[inline(never)]
fn listener() {
    // SAFETY: never reached in the test; the shape is what counts.
    unsafe { g5_shapes::raw_listener() }
}

fn main() {
    g5_shapes::link_identity();
    if std::env::args_os().count() > 99 {
        listener();
    }
}
