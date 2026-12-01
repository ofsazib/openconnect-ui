//! Review r2 finding 1, shape 2: a listener under `cfg(not(coverage))`.
fn main() {
    g5_shapes::link_identity();
    #[cfg(not(coverage))]
    std::hint::black_box(g5_shapes::listen as fn());
}
