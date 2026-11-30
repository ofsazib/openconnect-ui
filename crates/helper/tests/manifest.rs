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

fn workspace_toml(name: &str) -> toml::Table {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(name);
    toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// T16 (AC4, D1): the team id is written once, empty in this checkout, and compiled in as the
/// build's policy (a dev build).
#[test]
fn team_id_is_empty_and_compiled_in() {
    let doc = workspace_toml("Cargo.toml");
    let team = doc["workspace"]["metadata"]["app"]["team-id"]
        .as_str()
        .unwrap();
    assert_eq!(team, ocui_core::TEAM_ID);
    assert_eq!(team, "");
    assert_eq!(
        ocui_core::ipc::BUILD_SIGNATURE_POLICY,
        ocui_core::ipc::SignaturePolicy::DevBuild
    );
}

/// T17 (AC3, G3): clippy refuses exactly the six pid and path lookups, each with a reason.
#[test]
fn clippy_bans_pid_lookups() {
    let doc = workspace_toml("clippy.toml");
    let paths = |key: &str| -> Vec<String> {
        let mut v: Vec<String> = doc[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                let reason = e["reason"].as_str().unwrap();
                assert!(reason.starts_with("task 030: "), "{reason}");
                assert!(e.get("allow-invalid").is_none(), "{e:?}");
                e["path"].as_str().unwrap().to_owned()
            })
            .collect();
        v.sort();
        v
    };
    assert_eq!(
        paths("disallowed-methods"),
        [
            "security_framework::os::macos::code_signing::GuestAttributes::set_other",
            "security_framework::os::macos::code_signing::GuestAttributes::set_pid",
            "security_framework::os::macos::code_signing::SecCode::path",
            "security_framework::os::macos::code_signing::SecStaticCode::from_path",
            "tokio::net::unix::UCred::pid",
        ]
    );
    assert_eq!(
        paths("disallowed-types"),
        ["nix::sys::socket::sockopt::LocalPeerPid"]
    );
}
