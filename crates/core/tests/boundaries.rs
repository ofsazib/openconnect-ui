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
    let allowed: BTreeSet<String> = ["serde", "serde_json", "thiserror", "toml", "uuid", "idna"]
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
