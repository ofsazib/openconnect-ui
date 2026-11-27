//! Task 017's build settings, read with their own parsers: both Mac targets in
//! `rust-toolchain.toml`, the forced macOS 13.0 deployment target in `.cargo/config.toml`, and
//! the `perf-selftest` feature kept out of the product (not default, enabled by no member, and
//! `make bundle`'s cargo line passes no feature flag).

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn toml_file(rel: &str) -> toml::Table {
    fs::read_to_string(repo().join(rel))
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn toolchain_lists_both_mac_targets() {
    let t = toml_file("rust-toolchain.toml");
    let targets: Vec<&str> = t["toolchain"]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(targets, ["aarch64-apple-darwin", "x86_64-apple-darwin"]);
}

#[test]
fn cargo_config_pins_macos_13() {
    let t = toml_file(".cargo/config.toml");
    let var = t["env"]["MACOSX_DEPLOYMENT_TARGET"].as_table().unwrap();
    assert_eq!(var.len(), 2, "{var:?}");
    assert_eq!(var["value"].as_str(), Some("13.0"));
    assert_eq!(var["force"].as_bool(), Some(true));
}

#[test]
fn perf_selftest_is_off_in_the_product() {
    let out = Command::new("cargo")
        .current_dir(repo())
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let packages = meta["packages"].as_array().unwrap();
    let agent = packages.iter().find(|p| p["name"] == "agent").unwrap();
    let features = agent["features"].as_object().unwrap();
    assert!(features.contains_key("perf-selftest"));
    let default = features.get("default").and_then(|d| d.as_array());
    assert!(
        default.is_none_or(|d| !d.iter().any(|f| f == "perf-selftest")),
        "{default:?}"
    );
    for p in packages {
        for dep in p["dependencies"].as_array().unwrap() {
            assert_ne!(dep["name"], "agent", "{} depends on agent", p["name"]);
        }
    }

    let mut make = Command::new("make");
    make.current_dir(repo()).args(["-n", "bundle"]);
    for var in ["MAKEFLAGS", "MFLAGS", "MAKELEVEL"] {
        make.env_remove(var);
    }
    let out = make.output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let line = stdout
        .lines()
        .find(|l| l.starts_with("cargo build"))
        .unwrap_or_else(|| panic!("no cargo build line: {stdout}"));
    let words: Vec<&str> = line.split_whitespace().collect();
    assert!(
        words
            .windows(2)
            .any(|w| w == ["--target", "aarch64-apple-darwin"])
            && words
                .windows(2)
                .any(|w| w == ["--target", "x86_64-apple-darwin"]),
        "{line}"
    );
    assert!(
        !words
            .iter()
            .any(|w| w.starts_with("--features") || *w == "--all-features" || *w == "-F"),
        "{line}"
    );
}
