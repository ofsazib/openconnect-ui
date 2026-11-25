//! Having an integration test makes cargo build this package's `fake-openconnect` binary on
//! every `--workspace` test build, so the Helper tests that run it never meet a stale copy (task
//! 006 round 2). This test also checks that `fake_bin()` finds the binary cargo just built.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[test]
fn fake_bin_is_the_binary_cargo_built() {
    let built = std::fs::canonicalize(env!("CARGO_BIN_EXE_fake-openconnect")).unwrap();
    let found = std::fs::canonicalize(ocui_test_support::fake::fake_bin()).unwrap();
    assert_eq!(found, built);
}
