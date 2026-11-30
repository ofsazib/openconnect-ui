//! Workspace boundaries (architecture.md → _Boundaries and dependencies_), read from
//! `cargo metadata`'s JSON.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::collections::BTreeSet;
use std::process::Command;

use serde_json::Value;

fn metadata() -> Value {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let out = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn deps(meta: &Value, package: &str, kind: Option<&str>) -> BTreeSet<String> {
    let pkg = meta["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == package)
        .unwrap();
    pkg["dependencies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["kind"].as_str() == kind)
        .map(|d| d["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn core_has_no_os_or_runtime_dependency() {
    let meta = metadata();
    // The closed list: serde for the IPC messages, thiserror for typed errors, the pure-Rust
    // logging and secret crates (no OS binding, no async runtime), toml, uuid and idna for the
    // Profile model and its profiles.toml codec, and the pure-Rust TOTP crates (task 019:
    // data-encoding, hmac, sha1, sha2, zeroize).
    let allowed: BTreeSet<String> = [
        "data-encoding",
        "hmac",
        "idna",
        "secrecy",
        "serde",
        "serde_json",
        "sha1",
        "sha2",
        "thiserror",
        "toml",
        "tracing",
        "tracing-appender",
        "tracing-subscriber",
        "uuid",
        "zeroize",
    ]
    .map(str::to_owned)
    .into();
    let normal = deps(&meta, "ocui-core", None);
    assert!(normal.is_subset(&allowed), "core depends on {normal:?}");
}

#[test]
fn agent_and_helper_never_depend_on_each_other() {
    let meta = metadata();
    for (from, to) in [("agent", "helper"), ("helper", "agent")] {
        for kind in [None, Some("dev"), Some("build")] {
            assert!(
                !deps(&meta, from, kind).contains(to),
                "{from} depends on {to} ({kind:?})"
            );
        }
        assert!(
            deps(&meta, from, None).contains("ocui-core"),
            "{from} must depend on core"
        );
    }
}

#[test]
fn test_support_is_only_a_dev_dependency() {
    let meta = metadata();
    for member in ["ocui-core", "agent", "helper"] {
        for kind in [None, Some("build")] {
            assert!(
                !deps(&meta, member, kind).contains("ocui-test-support"),
                "{member} depends on ocui-test-support ({kind:?})"
            );
        }
        assert!(
            deps(&meta, member, Some("dev")).contains("ocui-test-support"),
            "{member} must have ocui-test-support as a dev-dependency"
        );
    }
}

#[test]
fn test_support_depends_only_on_its_closed_list() {
    let meta = metadata();
    // The closed list: tracing for capture_logs(); tempfile and tokio (signal handlers) for the
    // fake-openconnect binary and its FakeDir fixture (task 006). test-support stays a
    // dev-dependency only (test_support_is_only_a_dev_dependency).
    let allowed: BTreeSet<String> = ["tempfile", "tokio", "tracing", "tracing-subscriber"]
        .map(str::to_owned)
        .into();
    let normal = deps(&meta, "ocui-test-support", None);
    assert!(
        normal.is_subset(&allowed),
        "test-support depends on {normal:?}"
    );
    assert!(deps(&meta, "ocui-test-support", Some("build")).is_empty());
}
