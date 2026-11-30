//! Review r2 finding 1, shape 3 (Known limit 11's other slice): a listener under
//! `cfg(target_arch = "x86_64")`.
fn main() {
    g5_shapes::link_identity();
    #[cfg(target_arch = "x86_64")]
    std::hint::black_box(g5_shapes::listen as fn());
}
