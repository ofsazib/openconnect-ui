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

/// `cargo metadata`'s `target` string for a `[target.'cfg(target_os = "macos")'.…]` table.
const MACOS: &str = "cfg(target_os = \"macos\")";

/// One dependency of a package: its name and its target (`None` for an untargeted table).
type Dep = (String, Option<String>);

/// The `(name, target)` pairs of `package`'s dependencies of `kind`.
fn deps_by_target(meta: &Value, package: &str, kind: Option<&str>) -> BTreeSet<Dep> {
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
        .map(|d| {
            (
                d["name"].as_str().unwrap().to_owned(),
                d["target"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

/// The entries of `deps` outside the closed lists. Three target kinds: untargeted (`None`), kept
/// only if the name is in `any`; the macOS table ([`MACOS`]), kept only if the name is in
/// `macos_only`; every other target string, refused.
fn outside_closed_list(deps: &BTreeSet<Dep>, any: &[&str], macos_only: &[&str]) -> BTreeSet<Dep> {
    deps.iter()
        .filter(|(name, target)| match target.as_deref() {
            None => !any.contains(&name.as_str()),
            Some(MACOS) => !macos_only.contains(&name.as_str()),
            Some(_) => true,
        })
        .cloned()
        .collect()
}

#[test]
fn closed_list_check_refuses_each_unlisted_shape() {
    let any = ["tokio"];
    let macos_only = ["block2"];
    // (name, target, allowed)
    let table: [(&str, Option<&str>, bool); 8] = [
        ("tokio", None, true),
        ("block2", Some(MACOS), true),
        ("block2", None, false),
        ("block2", Some("cfg(unix)"), false),
        ("tokio", Some(MACOS), false),
        ("tokio", Some("cfg(windows)"), false),
        ("unlisted", None, false),
        ("unlisted", Some(MACOS), false),
    ];
    for (name, target, allowed) in table {
        let dep: Dep = (name.to_owned(), target.map(str::to_owned));
        let deps: BTreeSet<Dep> = [dep.clone()].into();
        let outside = outside_closed_list(&deps, &any, &macos_only);
        assert_eq!(
            outside.is_empty(),
            allowed,
            "{dep:?}: outside the closed list = {outside:?}"
        );
    }
}

#[test]
fn core_has_no_os_or_runtime_dependency() {
    let meta = metadata();
    // The closed list: serde for the IPC messages, thiserror for typed errors, the pure-Rust
    // logging and secret crates (no OS binding, no async runtime), toml, uuid and idna for the
    // Profile model and its profiles.toml codec, the pure-Rust TOTP crates (task 019:
    // data-encoding, hmac, sha1, sha2, zeroize) and quick-xml for the AnyConnect XML Profile
    // import (task 033; pure Rust, default features off, its one normal dependency is memchr).
    // No target-specific dependency is allowed in core.
    let any = [
        "data-encoding",
        "hmac",
        "idna",
        "quick-xml",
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
    ];
    let normal = deps_by_target(&meta, "ocui-core", None);
    let outside = outside_closed_list(&normal, &any, &[]);
    assert!(outside.is_empty(), "core depends on {outside:?}");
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
    // fake-openconnect binary and its FakeDir fixture (task 006); nix (getegid) and sha2 (the
    // manifest's SHA-256) for FakeDir's openconnect copy (task 031). Apple-only, in the
    // `cfg(target_os = "macos")` table only: block2 for xpc-probe's libxpc handlers (task
    // 030.01). test-support stays a dev-dependency only (test_support_is_only_a_dev_dependency).
    let any = [
        "nix",
        "sha2",
        "tempfile",
        "tokio",
        "tracing",
        "tracing-subscriber",
    ];
    let macos_only = ["block2"];
    let normal = deps_by_target(&meta, "ocui-test-support", None);
    let outside = outside_closed_list(&normal, &any, &macos_only);
    assert!(outside.is_empty(), "test-support depends on {outside:?}");
    assert!(deps(&meta, "ocui-test-support", Some("build")).is_empty());
}
