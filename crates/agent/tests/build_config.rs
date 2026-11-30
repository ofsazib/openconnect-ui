//! Task 017's build settings, read with their own parsers: both Mac targets in
//! `rust-toolchain.toml`, the forced macOS 13.0 deployment target in `.cargo/config.toml`, and
//! the `perf-selftest` feature kept out of the product (not default, enabled by no member, and
//! `make bundle`'s cargo line passes no feature flag). Task 024: the event loop's builder chain
//! turns winit's default app menu off (read with `syn`), and the core crate does not depend on
//! `global-hotkey`.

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

/// The method names of the receiver chain of `expr`, outermost first, with each call's
/// arguments.
fn chain(expr: &syn::Expr) -> Vec<(String, Vec<syn::Expr>)> {
    let mut out = Vec::new();
    let mut cur = expr;
    while let syn::Expr::MethodCall(m) = cur {
        out.push((m.method.to_string(), m.args.iter().cloned().collect()));
        cur = &m.receiver;
    }
    out
}

struct CountCalls(usize);

impl<'ast> syn::visit::Visit<'ast> for CountCalls {
    fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
        if m.method == "with_default_menu" {
            self.0 += 1;
        }
        syn::visit::visit_expr_method_call(self, m);
    }
}

/// `Ok` when `source`'s `fn event_loop` returns one builder chain ending in `.build()` that holds
/// `with_default_menu(false)` (a literal), and the body has no other `with_default_menu` call.
fn check_event_loop(source: &str) -> Result<(), String> {
    use syn::visit::Visit as _;
    let file = syn::parse_file(source).map_err(|e| e.to_string())?;
    let f = file
        .items
        .iter()
        .find_map(|i| match i {
            syn::Item::Fn(f) if f.sig.ident == "event_loop" => Some(f),
            _ => None,
        })
        .ok_or("no fn event_loop")?;
    let Some(syn::Stmt::Expr(tail, None)) = f.block.stmts.last() else {
        return Err("no tail expression".to_owned());
    };
    let calls = chain(tail);
    if calls.first().map(|(n, _)| n.as_str()) != Some("build") {
        return Err("the tail is not a .build() chain".to_owned());
    }
    let menu: Vec<_> = calls
        .iter()
        .filter(|(n, _)| n == "with_default_menu")
        .collect();
    let [(_, args)] = menu.as_slice() else {
        return Err(format!(
            "{} with_default_menu calls in the chain",
            menu.len()
        ));
    };
    let false_lit = matches!(
        args.as_slice(),
        [syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Bool(b), .. })] if !b.value
    );
    if !false_lit {
        return Err("with_default_menu's argument is not the literal false".to_owned());
    }
    let mut count = CountCalls(0);
    count.visit_block(&f.block);
    if count.0 != 1 {
        return Err(format!("{} with_default_menu calls in the body", count.0));
    }
    Ok(())
}

/// Task 024 T30 (plan fix PF2): the Agent's event loop has no default app menu.
#[test]
fn event_loop_has_no_default_menu() {
    let real = fs::read_to_string(repo().join("crates/agent/src/platform/macos.rs")).unwrap();
    assert_eq!(check_event_loop(&real), Ok(()));
    let reds = [
        "fn event_loop() -> R { EventLoop::with_user_event().with_activation_policy(P).build() }",
        "fn event_loop() -> R { EventLoop::with_user_event().with_default_menu(true).build() }",
        "fn event_loop() -> R { EventLoop::with_user_event().with_default_menu(x).build() }",
        "fn event_loop() -> R { let _ = b.with_default_menu(false); EventLoop::with_user_event().build() }",
        "fn event_loop() -> R { let _ = b.with_default_menu(false); EventLoop::with_user_event().with_default_menu(false).build() }",
    ];
    for red in reds {
        assert!(check_event_loop(red).is_err(), "{red}");
    }
}

/// Task 024 T26: the OS-neutral core does not depend on `global-hotkey` (the toggle rule lives
/// there; the Carbon calls live in the Agent's `platform::hotkey`).
#[test]
fn core_has_no_hotkey_dependency() {
    let core = toml_file("crates/core/Cargo.toml");
    for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(t) = core.get(table).and_then(toml::Value::as_table) {
            assert!(!t.contains_key("global-hotkey"), "{table}");
        }
    }
    let agent = toml_file("crates/agent/Cargo.toml");
    let mac = &agent["target"]["cfg(target_os = \"macos\")"]["dependencies"];
    assert!(mac.get("global-hotkey").is_some());
}
