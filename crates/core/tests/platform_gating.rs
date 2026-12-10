//! Platform gating (task 051, NFR-PLAT-004; ADR 0020's target-gating rules).
//!
//! G1: outside platform files (a `platform` path component, or a file named `platform.rs`), every
//! `crates/*/src/**/*.rs` file is parsed with `syn` and refused when it has (closed allow-list,
//! everything else refused):
//! - a `cfg` / `cfg_attr` / `cfg!` predicate naming anything but `test`, `debug_assertions`, `doc`,
//!   `unix`, `feature = "<str>"` and the combinators `all`, `any`, `not`;
//! - a path, `use` tree or attribute argument path with a segment named `consts` (raw `r#consts`
//!   too), except at index 2 of a path starting `std::f32`, `std::f64`, `core::f32` or `core::f64`
//!   (runtime OS detection: `std::env::consts` is reachable only through a path or `use` that names
//!   `consts`, so its binding under another name or a glob is refused at the `use`);
//! - a path, `use` tree, `extern crate` or attribute path (also inside an attribute argument that
//!   parses as a comma list of `syn::Meta`) whose first segment is a crate of the file's macOS set:
//!   its crate's `cfg(target_os = "macos")` normal and dev dependencies (`-` → `_`), or for a
//!   `crates/<dir>` that is not a workspace member the union over all members;
//! - an `extern` block, or a `link` / `link_name` attribute.
//!
//! Names are compared after removing `r#`; a `cfg`, `cfg_attr`, `link` or `link_name` attribute or
//! `cfg!` macro is matched on its last path segment (`std::cfg!` too).
//!
//! It does not read `macro_rules!` bodies, macro arguments, proc-macro output, `build.rs` or
//! `tests/`, nor a `consts` item re-exported under another name by a platform file or another
//! crate, nor OS detection by other means (task 051 Known limit 5).
//!
//! G3: the agent's, the Helper's and `ocui`'s dependency tables are closed lists: one untargeted
//! list and one `cfg(target_os = "macos")` list each; any other target table is refused.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::visit::Visit;
use syn::{Meta, Token};

/// `cargo metadata`'s `target` string for a `[target.'cfg(target_os = "macos")'.…]` table.
const MACOS: &str = "cfg(target_os = \"macos\")";

/// The cfg leaves allowed outside platform files.
const CFG_LEAVES: [&str; 4] = ["test", "debug_assertions", "doc", "unix"];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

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

/// One dependency of a package: its name and its target (`None` for an untargeted table).
type Dep = (String, Option<String>);

fn package<'a>(meta: &'a Value, name: &str) -> &'a Value {
    meta["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap()
}

/// The `(name, target)` pairs of `package`'s normal dependencies.
fn normal_deps(meta: &Value, name: &str) -> BTreeSet<Dep> {
    package(meta, name)["dependencies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["kind"].is_null())
        .map(|d| {
            (
                d["name"].as_str().unwrap().to_owned(),
                d["target"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

/// The entries of `deps` outside the closed lists: untargeted kept only if in `any`; the macOS
/// table only if in `macos_only`; every other target string refused.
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

/// The macOS set of each workspace member, keyed by its `crates/<dir>` name: the names (`-` →
/// `_`) of its `cfg(target_os = "macos")` normal and dev dependencies.
fn macos_sets(meta: &Value) -> BTreeMap<String, BTreeSet<String>> {
    let mut out = BTreeMap::new();
    for p in meta["packages"].as_array().unwrap() {
        let manifest = PathBuf::from(p["manifest_path"].as_str().unwrap());
        let dir = manifest
            .parent()
            .and_then(Path::file_name)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let set = p["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["target"].as_str() == Some(MACOS))
            .filter(|d| d["kind"].is_null() || d["kind"] == "dev")
            .map(|d| d["name"].as_str().unwrap().replace('-', "_"))
            .collect();
        out.insert(dir, set);
    }
    out
}

/// Whether `rel` (a path under `crates/`) is a platform file: a `platform` component, or a file
/// named `platform.rs`.
fn is_platform_file(rel: &Path) -> bool {
    rel.components()
        .any(|c| matches!(c, Component::Normal(n) if n == "platform"))
        || rel.file_name().is_some_and(|n| n == "platform.rs")
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rs_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

struct Checker<'a> {
    macos: &'a BTreeSet<String>,
    out: Vec<String>,
}

fn ident_of(path: &syn::Path) -> Option<String> {
    path.get_ident().map(ToString::to_string)
}

/// An identifier's name without the raw-identifier `r#` prefix.
fn name(i: &syn::Ident) -> String {
    i.unraw().to_string()
}

/// Whether `path`'s last segment is `want` (raw prefix removed).
fn last_is(path: &syn::Path, want: &str) -> bool {
    path.segments.last().is_some_and(|s| name(&s.ident) == want)
}

/// Rule (b)'s allow-list: a `consts` segment at index `i` of `segs` passes only at index 2 after
/// `std` or `core` and then `f32` or `f64`; every other position or prefix is refused.
fn consts_allowed(segs: &[String], i: usize) -> bool {
    i == 2
        && matches!(segs[0].as_str(), "std" | "core")
        && matches!(segs[1].as_str(), "f32" | "f64")
}

/// The violation of rule (b).
const CONSTS: &str = "runtime OS detection consts";

impl Checker<'_> {
    fn root(&mut self, name: &str, what: &str) {
        if self.macos.contains(name) {
            self.out.push(format!("{what} root {name}"));
        }
    }

    /// Rule (b) over a whole path: one violation per `consts` segment off the allow-list.
    fn consts(&mut self, segs: &[String]) {
        for (i, s) in segs.iter().enumerate() {
            if s == "consts" && !consts_allowed(segs, i) {
                self.out.push(CONSTS.to_owned());
            }
        }
    }

    /// One cfg predicate (closed grammar; everything else is a violation).
    fn pred(&mut self, meta: &Meta) {
        match meta {
            Meta::Path(p) => match ident_of(p) {
                Some(k) if CFG_LEAVES.contains(&k.as_str()) => {}
                _ => self.out.push(format!("cfg key {}", path_text(p))),
            },
            Meta::NameValue(nv) => {
                let is_str = matches!(
                    &nv.value,
                    syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(_),
                        ..
                    })
                );
                if !(nv.path.is_ident("feature") && is_str) {
                    self.out.push(format!("cfg key {}", path_text(&nv.path)));
                }
            }
            Meta::List(l) => match ident_of(&l.path).as_deref() {
                Some("all" | "any" | "not") => {
                    match l.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) {
                        Ok(items) => items.iter().for_each(|m| self.pred(m)),
                        Err(_) => self.out.push("cfg predicate does not parse".to_owned()),
                    }
                }
                _ => self.out.push(format!("cfg key {}", path_text(&l.path))),
            },
        }
    }

    /// The path roots of an attribute argument meta (and its nested lists, when they parse).
    fn meta_roots(&mut self, meta: &Meta) {
        let path = meta.path();
        if last_is(path, "cfg") {
            match meta {
                Meta::List(l) => match l.parse_args::<Meta>() {
                    Ok(p) => self.pred(&p),
                    Err(_) => self.out.push("cfg predicate does not parse".to_owned()),
                },
                _ => self.out.push("cfg is not a list".to_owned()),
            }
            return;
        }
        if last_is(path, "cfg_attr") {
            self.cfg_attr(meta);
            return;
        }
        if last_is(path, "link") || last_is(path, "link_name") {
            self.out.push(format!("attribute {}", path_text(path)));
        }
        let segs = segments(path);
        if let Some(first) = segs.first() {
            self.root(first, "attribute path");
        }
        self.consts(&segs);
        if let Meta::List(l) = meta
            && let Ok(items) = l.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        {
            items.iter().for_each(|m| self.meta_roots(m));
        }
    }

    fn cfg_attr(&mut self, meta: &Meta) {
        let Meta::List(l) = meta else {
            self.out.push("cfg_attr is not a list".to_owned());
            return;
        };
        match l.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) {
            Ok(items) => {
                let mut it = items.iter();
                match it.next() {
                    Some(p) => self.pred(p),
                    None => self.out.push("cfg_attr without a predicate".to_owned()),
                }
                it.for_each(|m| self.meta_roots(m));
            }
            Err(_) => self.out.push("cfg_attr does not parse".to_owned()),
        }
    }

    fn use_tree(&mut self, tree: &syn::UseTree, prefix: &[String]) {
        match tree {
            syn::UseTree::Path(p) => {
                let mut next = prefix.to_vec();
                next.push(name(&p.ident));
                if prefix.is_empty() {
                    self.root(&next[0], "use");
                }
                if next[prefix.len()] == "consts" && !consts_allowed(&next, prefix.len()) {
                    self.out.push(CONSTS.to_owned());
                    return;
                }
                self.use_tree(&p.tree, &next);
            }
            syn::UseTree::Name(n) => self.use_leaf(prefix, &name(&n.ident)),
            syn::UseTree::Rename(r) => self.use_leaf(prefix, &name(&r.ident)),
            syn::UseTree::Glob(_) => {}
            syn::UseTree::Group(g) => g.items.iter().for_each(|t| self.use_tree(t, prefix)),
        }
    }

    fn use_leaf(&mut self, prefix: &[String], name: &str) {
        if prefix.is_empty() {
            self.root(name, "use");
        }
        if name == "consts" {
            let mut full = prefix.to_vec();
            full.push(name.to_owned());
            if !consts_allowed(&full, prefix.len()) {
                self.out.push(CONSTS.to_owned());
            }
        }
    }
}

fn path_text(p: &syn::Path) -> String {
    segments(p).join("::")
}

/// A path's segment names (raw prefix removed).
fn segments(p: &syn::Path) -> Vec<String> {
    p.segments.iter().map(|s| name(&s.ident)).collect()
}

impl<'ast> Visit<'ast> for Checker<'_> {
    fn visit_attribute(&mut self, attr: &'ast syn::Attribute) {
        self.meta_roots(&attr.meta);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if last_is(&mac.path, "cfg") {
            match mac.parse_body::<Meta>() {
                Ok(p) => self.pred(&p),
                Err(_) => self.out.push("cfg! predicate does not parse".to_owned()),
            }
        }
        syn::visit::visit_macro(self, mac);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let segs = segments(path);
        if (segs.len() >= 2 || path.leading_colon.is_some())
            && let Some(first) = segs.first()
        {
            self.root(first, "path");
        }
        self.consts(&segs);
        syn::visit::visit_path(self, path);
    }

    fn visit_item_use(&mut self, u: &'ast syn::ItemUse) {
        self.use_tree(&u.tree, &[]);
        for a in &u.attrs {
            self.visit_attribute(a);
        }
    }

    fn visit_item_extern_crate(&mut self, e: &'ast syn::ItemExternCrate) {
        self.root(&name(&e.ident), "extern crate");
        syn::visit::visit_item_extern_crate(self, e);
    }

    fn visit_item_foreign_mod(&mut self, m: &'ast syn::ItemForeignMod) {
        self.out.push("extern block".to_owned());
        syn::visit::visit_item_foreign_mod(self, m);
    }
}

/// G1's violations in one source file (`macos`: the file's macOS set).
fn check_source(src: &str, macos: &BTreeSet<String>) -> Vec<String> {
    let Ok(file) = syn::parse_file(src) else {
        return vec!["file does not parse".to_owned()];
    };
    let mut c = Checker {
        macos,
        out: Vec::new(),
    };
    c.visit_file(&file);
    c.out
}

/// G1 over the real tree: every non-platform file under `crates/*/src`.
#[test]
fn os_selection_only_in_platform_files() {
    let meta = metadata();
    let sets = macos_sets(&meta);
    let union: BTreeSet<String> = sets.values().flatten().cloned().collect();
    let crates = repo().join("crates");
    let mut violations = Vec::new();
    let mut checked = 0;
    for entry in std::fs::read_dir(&crates).unwrap() {
        let dir = entry.unwrap().path();
        let src = dir.join("src");
        if !src.is_dir() {
            continue;
        }
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let set = sets.get(&name).unwrap_or(&union);
        let mut files = Vec::new();
        rs_files(&src, &mut files);
        for f in files {
            let rel = f.strip_prefix(&crates).unwrap();
            if is_platform_file(rel) {
                continue;
            }
            checked += 1;
            let text = std::fs::read_to_string(&f).unwrap();
            for v in check_source(&text, set) {
                violations.push(format!("{}: {v}", rel.display()));
            }
        }
    }
    assert!(checked > 100, "only {checked} files checked");
    assert_eq!(violations, Vec::<String>::new());
}

/// T2 (G1, guard rule 5): each construct, defined here, gets its exact violation; the passing
/// controls get none. `test_os_crate` stands for a crate of the macOS set.
#[test]
fn cfg_check_refuses_each_unknown_construct() {
    let set: BTreeSet<String> = ["test_os_crate".to_owned()].into();
    let refused: &[(&str, &[&str])] = &[
        (
            "#[cfg(target_os = \"macos\")] fn a(){}",
            &["cfg key target_os"],
        ),
        ("#[cfg(made_up_key)] fn a(){}", &["cfg key made_up_key"]),
        (
            "#[cfg(all(test, target_arch = \"x86_64\"))] fn a(){}",
            &["cfg key target_arch"],
        ),
        (
            "#[cfg_attr(target_os = \"linux\", allow(dead_code))] fn a(){}",
            &["cfg key target_os"],
        ),
        (
            "#[cfg_attr(test, cfg(target_vendor = \"apple\"))] fn a(){}",
            &["cfg key target_vendor"],
        ),
        (
            "fn a() -> bool { cfg!(target_os = \"linux\") }",
            &["cfg key target_os"],
        ),
        ("fn a() -> &'static str { std::env::consts::OS }", &[CONSTS]),
        ("use std::env::consts::FAMILY as F;", &[CONSTS]),
        ("#[cfg(feature)] fn a(){}", &["cfg key feature"]),
        ("#[cfg = \"x\"] fn a(){}", &["cfg is not a list"]),
        ("fn a( {", &["file does not parse"]),
        ("use test_os_crate::Thing;", &["use root test_os_crate"]),
        (
            "fn a() { test_os_crate::f() }",
            &["path root test_os_crate"],
        ),
        (
            "fn a() { ::test_os_crate::f() }",
            &["path root test_os_crate"],
        ),
        ("use test_os_crate as t;", &["use root test_os_crate"]),
        (
            "extern crate test_os_crate as t;",
            &["extern crate root test_os_crate"],
        ),
        ("fn a(_: test_os_crate::T) {}", &["path root test_os_crate"]),
        (
            "impl test_os_crate::Tr for X {}",
            &["path root test_os_crate"],
        ),
        (
            "fn a() { test_os_crate::m!() }",
            &["path root test_os_crate"],
        ),
        (
            "#[derive(test_os_crate::Thing)] struct S;",
            &["attribute path root test_os_crate"],
        ),
        (
            "#[test_os_crate::attr] fn a(){}",
            &["attribute path root test_os_crate"],
        ),
        ("unsafe extern \"C\" { fn f(); }", &["extern block"]),
        ("extern \"C\" {}", &["extern block"]),
        (
            "#[link(name = \"x\")] unsafe extern \"C\" {}",
            &["extern block", "attribute link"],
        ),
        ("#[link_name = \"y\"] fn a(){}", &["attribute link_name"]),
    ];
    for (src, want) in refused {
        assert_eq!(check_source(src, &set), want.to_vec(), "{src}");
    }
    let passing = [
        "#[cfg(test)] fn a(){}",
        "#[cfg(not(debug_assertions))] fn a(){}",
        "#[cfg(any(test, unix))] fn a(){}",
        "#[cfg(feature = \"x\")] fn a(){}",
        "#[cfg(doc)] fn a(){}",
        "#[cfg_attr(test, allow(dead_code))] fn a(){}",
        "use libc::ENOTCONN;",
        "use crate::test_os_crate::X;",
        "fn a() { other_crate::f() }",
        "fn a() { let test_os_crate = 1; let _ = test_os_crate; }",
        "use std::f64::consts::TAU;",
        "use std::f64::consts::*;",
        "use std::f32::{consts::PI};",
        "fn a() -> f32 { std::f32::consts::PI }",
        "fn a() -> f64 { ::core::f64::consts::E }",
        "fn a(s: S) -> u8 { s.consts }",
    ];
    for src in passing {
        assert_eq!(check_source(src, &set), Vec::<String>::new(), "{src}");
    }
}

/// T2c (G1 rule (b), round-2 F1, guard rule 5): every way of naming or binding a `consts` module,
/// and a `consts` module defined here, is refused at the `use` or the path; raw identifiers and
/// qualified `cfg!` / attribute paths name the same thing as their plain spelling.
#[test]
fn os_detection_check_refuses_every_consts_binding() {
    let set: BTreeSet<String> = ["test_os_crate".to_owned()].into();
    let consts: [(&str, usize); 18] = [
        (
            "use std::env::consts as k; fn a()->bool{ k::OS == \"macos\" }",
            1,
        ),
        (
            "use std::env::consts::*; fn a()->bool{ OS == \"macos\" }",
            1,
        ),
        (
            "use std::env::consts::{self as k}; fn a()->bool{ k::OS == \"macos\" }",
            1,
        ),
        (
            "use std::env::consts::{self}; fn a()->&'static str{ consts::OS }",
            2,
        ),
        (
            "use std::env::consts; fn a()->&'static str{ consts::OS }",
            2,
        ),
        ("use std::env::{consts as k};", 1),
        ("use std::env::{consts::{OS as W}};", 1),
        (
            "use std::env as e; fn a()->&'static str{ e::consts::OS }",
            1,
        ),
        ("use std::env::*; fn a()->&'static str{ consts::ARCH }", 1),
        ("fn a()->&'static str{ ::std::env::consts::FAMILY }", 1),
        ("fn a()->&'static str{ std::env::r#consts::OS }", 1),
        ("use std::env::r#consts as k;", 1),
        (
            "mod m { pub mod consts { pub const X: u8 = 0; } } fn a()->u8{ m::consts::X }",
            1,
        ),
        ("use std::f64 as e; fn a()->f64{ e::consts::PI }", 1),
        ("fn a()->f64{ crate::f64::consts::PI }", 1),
        ("fn a()->f64{ std::f64::x::consts::PI }", 1),
        ("fn a()->f64{ std::f128::consts::PI }", 1),
        ("#[x(std::env::consts::OS)] fn a(){}", 1),
    ];
    for (src, n) in consts {
        assert_eq!(check_source(src, &set), vec![CONSTS; n], "{src}");
    }
    let spelled: [(&str, &[&str]); 7] = [
        ("#[r#link_name = \"y\"] fn a(){}", &["attribute link_name"]),
        (
            "#[cfg_attr(test, std::cfg(target_os = \"macos\"))] fn a(){}",
            &["cfg key target_os"],
        ),
        (
            "fn a() { r#test_os_crate::f() }",
            &["path root test_os_crate"],
        ),
        ("use r#test_os_crate::X;", &["use root test_os_crate"]),
        (
            "fn a() -> bool { std::cfg!(target_os = \"linux\") }",
            &["cfg key target_os"],
        ),
        (
            "fn a() -> bool { core::r#cfg!(target_os = \"linux\") }",
            &["cfg key target_os"],
        ),
        (
            "#[r#cfg(target_os = \"macos\")] fn a(){}",
            &["cfg key target_os"],
        ),
    ];
    for (src, want) in spelled {
        assert_eq!(check_source(src, &set), want.to_vec(), "{src}");
    }
}

/// T3: which files G1 skips.
#[test]
fn platform_file_classifier() {
    for skipped in [
        "agent/src/platform/x.rs",
        "agent/src/platform/sub/y.rs",
        "core/src/platform.rs",
        "test-support/src/platform/xpc_probe/main.rs",
    ] {
        assert!(is_platform_file(Path::new(skipped)), "{skipped}");
    }
    for checked in [
        "agent/src/ui/platformish.rs",
        "agent/src/platforms/x.rs",
        "agent/src/platform_x.rs",
        "agent/src/ui/tray.rs",
    ] {
        assert!(!is_platform_file(Path::new(checked)), "{checked}");
    }
}

/// T2b: the macOS sets come from the dependency tables G3 pins.
#[test]
fn macos_set_comes_from_metadata() {
    let sets = macos_sets(&metadata());
    let want =
        |names: &[&str]| -> BTreeSet<String> { names.iter().map(|n| (*n).to_owned()).collect() };
    assert_eq!(
        sets["agent"],
        want(&[
            "block2",
            "core_foundation",
            "egui_wgpu",
            "egui_winit",
            "exacl",
            "global_hotkey",
            "objc2",
            "objc2_app_kit",
            "objc2_core_location",
            "objc2_core_wlan",
            "objc2_foundation",
            "objc2_service_management",
            "objc2_user_notifications",
            "security_framework",
            "security_framework_sys",
            "system_configuration",
            "wgpu",
        ])
    );
    assert_eq!(sets["helper"], want(&["block2"]));
    assert_eq!(sets["test-support"], want(&["block2"]));
    assert_eq!(sets["core"], want(&[]));
    assert_eq!(sets["cli"], want(&[]));
}

/// G3: the agent's, the Helper's and `ocui`'s dependency tables are closed lists.
#[test]
fn dependency_tables_are_closed_lists() {
    let meta = metadata();
    let agent_any = [
        "ocui-core",
        "anyhow",
        "clap",
        "egui",
        "thiserror",
        "tokio",
        "tracing",
        "tray-icon",
        "winit",
        "accesskit_winit",
        "libc",
        "nix",
    ];
    let agent_macos = [
        "block2",
        "core-foundation",
        "exacl",
        "global-hotkey",
        "egui-wgpu",
        "egui-winit",
        "objc2",
        "objc2-app-kit",
        "objc2-foundation",
        "objc2-service-management",
        "objc2-user-notifications",
        "objc2-core-wlan",
        "objc2-core-location",
        "security-framework",
        "system-configuration",
        "wgpu",
    ];
    let helper_any = [
        "ocui-core",
        "anyhow",
        "clap",
        "exacl",
        "thiserror",
        "nix",
        "sha2",
        "tokio",
        "tracing",
    ];
    let cli_any = [
        "ocui-core",
        "agent",
        "clap",
        "nix",
        "serde_json",
        "thiserror",
        "tokio",
    ];
    let rows: [(&str, &[&str], &[&str]); 3] = [
        ("agent", &agent_any, &agent_macos),
        ("helper", &helper_any, &["block2"]),
        ("cli", &cli_any, &[]),
    ];
    for (name, any, macos) in rows {
        let outside = outside_closed_list(&normal_deps(&meta, name), any, macos);
        assert!(outside.is_empty(), "{name} depends on {outside:?}");
    }
}

/// G3, rule 5: each unlisted shape is refused; the listed pairs pass.
#[test]
fn closed_list_refuses_each_unlisted_shape() {
    let any = ["tokio"];
    let macos_only = ["objc2"];
    let table: [(&str, Option<&str>, bool); 7] = [
        ("tokio", None, true),
        ("objc2", Some(MACOS), true),
        ("objc2", None, false),
        ("tokio", Some("cfg(target_os = \"linux\")"), false),
        ("tokio", Some("cfg(unix)"), false),
        ("made-up-crate", None, false),
        ("made-up-crate", Some(MACOS), false),
    ];
    for (name, target, allowed) in table {
        let dep: Dep = (name.to_owned(), target.map(str::to_owned));
        let deps: BTreeSet<Dep> = [dep.clone()].into();
        assert_eq!(
            outside_closed_list(&deps, &any, &macos_only).is_empty(),
            allowed,
            "{dep:?}"
        );
    }
}
