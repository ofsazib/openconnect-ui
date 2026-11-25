//! T55b: the Helper's tests run two other members' binaries, and its manifest says so (the
//! `test-related` selection reads `test-uses-bins`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[test]
fn helper_test_uses_bins_names_agent_and_fake() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    let doc: toml::Table = toml::from_str(&text).unwrap();
    let uses: Vec<&str> = doc["package"]["metadata"]["app"]["test-uses-bins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(uses, ["agent", "ocui-test-support"]);
}
