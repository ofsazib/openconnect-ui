//! Review r2 finding 1, shape 1: a listener under `cfg(not(debug_assertions))`.
fn main() {
    g5_shapes::link_identity();
    #[cfg(not(debug_assertions))]
    std::hint::black_box(g5_shapes::listen as fn());
}
