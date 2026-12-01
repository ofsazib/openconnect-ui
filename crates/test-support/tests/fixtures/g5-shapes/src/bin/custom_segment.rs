//! Review r3 finding 1, sibling row: the raw-syscall listener placed in a segment of its own
//! (`__G5X,__text`).
#[unsafe(link_section = "__G5X,__text,regular,pure_instructions")]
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
