//! Task 017's build settings, read with their own parsers: both Mac targets in
//! `rust-toolchain.toml`, the forced macOS 13.0 deployment target in `.cargo/config.toml`, and
//! the `perf-selftest` feature kept out of the product (not default, enabled by no member, and
//! `make bundle`'s cargo line passes no feature flag). Task 024: the event loop's builder chain
//! turns winit's default app menu off (read with `syn`), and the core crate does not depend on
//! `global-hotkey`. Task 030.01 (G7): the `test-connector` feature stays out of the product
//! (Cargo.toml read as TOML), and outside it a `HelperEndpoint` holds only the libxpc
//! `XpcConnector` (`runtime/link.rs`'s closed `Transport` enum and the module declarations that
//! name it, read with `syn`), and `link.rs`'s shipped code is the pinned copy here (its `use`s,
//! item names, `impl` blocks and their method bodies, compared as parsed syntax). Task 030.02
//! (G4, AC 5): `.cargo/config.toml` holds only `[env] MACOSX_DEPLOYMENT_TARGET` (a closed list of
//! keys, read as TOML), so no `rustflags` (`--cfg feature="test-connector"` among them) reaches a
//! build through the repo's cargo config; the environment (`RUSTFLAGS` and its siblings),
//! `cargo --config` and configs outside the repo are not checked (task 030.02 Known limit 10).
//! Task 045 (ADR 0019): each font file in `crates/agent/assets/` has a row in the `## Fonts`
//! table of `packaging/third-party-header.md` whose licence is one of a closed list, and the
//! section holds that licence's text byte for byte.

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
    // Task 030.01: the `agent` dependencies are (closed list) the Agent's own dev-dependency
    // self-entry that turns `test-connector` on (G7) and, task 036 (ADR 0014), the `cli`
    // package's normal dependency with no feature named; any other dependent, kind or feature
    // list is refused.
    for p in packages {
        for dep in p["dependencies"].as_array().unwrap() {
            if dep["name"] != "agent" {
                continue;
            }
            let allowed = match p["name"].as_str() {
                Some("agent") => {
                    dep["kind"] == "dev" && dep["features"] == serde_json::json!(["test-connector"])
                }
                Some("cli") => dep["kind"].is_null() && dep["features"] == serde_json::json!([]),
                _ => false,
            };
            assert!(allowed, "{} depends on agent: {dep}", p["name"]);
        }
    }

    // KF-021 (task 047): the cargo line's targets are expanded by make itself
    // (`$(foreach … $(shell …))`), so `make -n` prints the `--target` words; a shell `$(…)` in the
    // recipe would be printed unexpanded by every GNU Make, since `-n` runs no recipe line.
    // `RELEASE_ARCH` (unset: both triples; arm64 / x86_64: that one, task 034.04) is set on the
    // command line, the way a person narrows a local build, and removed from the environment.
    for (arch, want) in [
        (None, &["aarch64-apple-darwin", "x86_64-apple-darwin"][..]),
        (Some("arm64"), &["aarch64-apple-darwin"][..]),
        (Some("x86_64"), &["x86_64-apple-darwin"][..]),
    ] {
        let mut make = Command::new("make");
        make.current_dir(repo()).args(["-n", "bundle"]);
        if let Some(a) = arch {
            make.arg(format!("RELEASE_ARCH={a}"));
        }
        for var in ["MAKEFLAGS", "MFLAGS", "MAKELEVEL", "RELEASE_ARCH"] {
            make.env_remove(var);
        }
        let out = make.output().unwrap();
        let stdout = String::from_utf8(out.stdout).unwrap();
        let line = stdout
            .lines()
            .find(|l| l.starts_with("cargo build"))
            .unwrap_or_else(|| panic!("{arch:?}: no cargo build line: {stdout}"));
        let words: Vec<&str> = line.split_whitespace().collect();
        let targets: Vec<&str> = words
            .windows(2)
            .filter(|w| w[0] == "--target")
            .map(|w| w[1])
            .collect();
        assert_eq!(targets, want, "{arch:?}: {line}");
        assert!(
            !words.iter().any(|w| w.starts_with("--features")
                || *w == "--all-features"
                || *w == "-F"
                || w.contains('$')),
            "{arch:?}: {line}"
        );
    }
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

// ---------- task 030.01 G7: the Agent's only shipped Helper transport ----------

/// The `test-connector` rules over one Agent manifest (closed list): the feature exists and is
/// empty; `default` and every other feature do not name it; the only dependency entry in any
/// table naming `agent` is `[dev-dependencies] agent = { path = ".", features =
/// ["test-connector"] }`. Each break is one line naming it.
fn test_connector_violations(manifest: &toml::Table) -> Vec<String> {
    let mut out = Vec::new();
    let features = manifest.get("features").and_then(toml::Value::as_table);
    match features.and_then(|f| f.get("test-connector")) {
        Some(toml::Value::Array(a)) if a.is_empty() => {}
        other => out.push(format!("feature test-connector is {other:?}, not []")),
    }
    for (name, list) in features.into_iter().flatten() {
        let names_it = list
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v.as_str() == Some("test-connector")));
        if names_it {
            out.push(format!("feature {name} names test-connector"));
        }
    }
    let mut tables: Vec<(String, &toml::Table)> = Vec::new();
    for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(t) = manifest.get(key).and_then(toml::Value::as_table) {
            tables.push((key.to_owned(), t));
        }
    }
    for (target, t) in manifest
        .get("target")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
    {
        for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
            if let Some(d) = t.get(key).and_then(toml::Value::as_table) {
                tables.push((format!("target.{target}.{key}"), d));
            }
        }
    }
    for (key, table) in tables {
        let Some(entry) = table.get("agent") else {
            continue;
        };
        let self_entry = key == "dev-dependencies"
            && entry.as_table().is_some_and(|e| {
                e.len() == 2
                    && e.get("path").and_then(toml::Value::as_str) == Some(".")
                    && e.get("features")
                        == Some(&toml::Value::Array(vec![toml::Value::String(
                            "test-connector".to_owned(),
                        )]))
            });
        if !self_entry {
            out.push(format!("{key} has an agent entry {entry}"));
        }
    }
    out
}

/// T18b (G7 a): the real Agent manifest keeps `test-connector` dev-only, and no other member
/// names `agent`.
#[test]
fn test_connector_feature_is_dev_only() {
    let agent = toml_file("crates/agent/Cargo.toml");
    assert_eq!(test_connector_violations(&agent), Vec::<String>::new());
    for member in ["crates/core", "crates/helper", "crates/test-support"] {
        let m = toml_file(&format!("{member}/Cargo.toml"));
        for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
            let has = m
                .get(key)
                .and_then(toml::Value::as_table)
                .is_some_and(|t| t.contains_key("agent"));
            assert!(!has, "{member} {key} names agent");
        }
    }
}

/// Whether `attrs` hold exactly `#[cfg(feature = "test-connector")]` (cfg attributes all hold,
/// so an item carrying it is compiled only with the feature, whatever else it carries).
fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| cfg_is(a, "feature = \"test-connector\""))
}

/// Whether `a` is exactly `#[cfg(<tokens>)]`.
fn cfg_is(a: &syn::Attribute, tokens: &str) -> bool {
    a.path().is_ident("cfg")
        && a.meta
            .require_list()
            .is_ok_and(|l| l.tokens.to_string() == tokens)
}

/// Whether `a` is a test-scope cfg (closed list): `#[cfg(feature = "test-connector")]` or
/// exactly `#[cfg(test)]`; a shipped build sets neither.
fn test_cfg(a: &syn::Attribute) -> bool {
    cfg_is(a, "feature = \"test-connector\"") || cfg_is(a, "test")
}

/// Whether `attrs` put their item in test scope (one [`test_cfg`] attribute: cfg attributes all
/// hold, so the item is compiled only in a test build, whatever else it carries).
fn test_scope(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(test_cfg)
}

/// The last segment of an attribute's path, for messages.
fn attr_name(a: &syn::Attribute) -> String {
    a.path()
        .segments
        .last()
        .map_or_else(String::new, |s| s.ident.to_string())
}

/// A type written as a path (closed list: an optional leading `::`, identifiers, and only types
/// of the same shape as angle-bracketed arguments), rendered `a::b<c::d>`; any other type is
/// `None`.
fn path_text(ty: &syn::Type) -> Option<String> {
    let syn::Type::Path(p) = ty else {
        return None;
    };
    if p.qself.is_some() {
        return None;
    }
    path_str(&p.path)
}

/// A path as [`path_text`] renders it; `None` for any argument that is not such a type.
fn path_str(path: &syn::Path) -> Option<String> {
    let mut out = String::new();
    if path.leading_colon.is_some() {
        out.push_str("::");
    }
    for (i, seg) in path.segments.iter().enumerate() {
        if i > 0 {
            out.push_str("::");
        }
        out.push_str(&seg.ident.to_string());
        match &seg.arguments {
            syn::PathArguments::None => {}
            syn::PathArguments::AngleBracketed(a) => {
                let mut args = Vec::new();
                for arg in &a.args {
                    let syn::GenericArgument::Type(t) = arg else {
                        return None;
                    };
                    args.push(path_text(t)?);
                }
                out.push('<');
                out.push_str(&args.join(", "));
                out.push('>');
            }
            syn::PathArguments::Parenthesized(_) => return None,
        }
    }
    Some(out)
}

/// One name an item introduces into its module: `(name, kind, depth)`, depth 0 = file level;
/// a `use` also carries the path it imports.
struct Decl {
    name: String,
    kind: &'static str,
    depth: usize,
    path: Option<String>,
}

/// Every leaf of a `use` tree as `(name it introduces, path it imports)`; a glob is
/// `("*", "<path>::*")`.
fn use_leaves(tree: &syn::UseTree, prefix: &str, out: &mut Vec<(String, String)>) {
    let join = |s: &str| {
        if prefix.is_empty() {
            s.to_owned()
        } else {
            format!("{prefix}::{s}")
        }
    };
    match tree {
        syn::UseTree::Path(p) => use_leaves(&p.tree, &join(&p.ident.to_string()), out),
        syn::UseTree::Name(n) => out.push((n.ident.to_string(), join(&n.ident.to_string()))),
        syn::UseTree::Rename(r) => out.push((r.rename.to_string(), join(&r.ident.to_string()))),
        syn::UseTree::Glob(_) => out.push(("*".to_owned(), join("*"))),
        syn::UseTree::Group(g) => {
            for t in &g.items {
                use_leaves(t, prefix, out);
            }
        }
    }
}

/// Every name the items of `file` introduce, at any depth (inline modules and function bodies
/// included): structs, enums, unions, type aliases, traits, functions, consts, statics, modules,
/// `extern crate`, `macro_rules!` and each `use` leaf (its rename when renamed).
fn declarations(file: &syn::File) -> Vec<Decl> {
    use syn::visit::Visit;
    struct V {
        out: Vec<Decl>,
        depth: usize,
    }
    fn uses(tree: &syn::UseTree, depth: usize, out: &mut Vec<Decl>) {
        let mut leaves = Vec::new();
        use_leaves(tree, "", &mut leaves);
        out.extend(leaves.into_iter().map(|(name, path)| Decl {
            name,
            kind: "use",
            depth,
            path: Some(path),
        }));
    }
    impl<'ast> Visit<'ast> for V {
        fn visit_item(&mut self, i: &'ast syn::Item) {
            let depth = self.depth;
            let named = |name: &syn::Ident, kind| Decl {
                name: name.to_string(),
                kind,
                depth,
                path: None,
            };
            let decl = match i {
                syn::Item::Struct(x) => Some(named(&x.ident, "struct")),
                syn::Item::Enum(x) => Some(named(&x.ident, "enum")),
                syn::Item::Union(x) => Some(named(&x.ident, "union")),
                syn::Item::Type(x) => Some(named(&x.ident, "type")),
                syn::Item::Trait(x) => Some(named(&x.ident, "trait")),
                syn::Item::TraitAlias(x) => Some(named(&x.ident, "trait alias")),
                syn::Item::Fn(x) => Some(named(&x.sig.ident, "fn")),
                syn::Item::Const(x) => Some(named(&x.ident, "const")),
                syn::Item::Static(x) => Some(named(&x.ident, "static")),
                syn::Item::Mod(x) => Some(named(&x.ident, "mod")),
                syn::Item::ExternCrate(x) => Some(named(
                    x.rename.as_ref().map_or(&x.ident, |(_, r)| r),
                    "extern crate",
                )),
                syn::Item::Macro(x) => x.ident.as_ref().map(|id| named(id, "macro_rules")),
                syn::Item::Use(x) => {
                    uses(&x.tree, self.depth, &mut self.out);
                    None
                }
                _ => None,
            };
            self.out.extend(decl);
            self.depth += 1;
            syn::visit::visit_item(self, i);
            self.depth -= 1;
        }
    }
    let mut v = V {
        out: Vec::new(),
        depth: 0,
    };
    v.visit_file(file);
    v.out
}

/// For each of `names`, its declarations other than one `want` kind at file level, as
/// `"<name> declared as <kind>"`, and `"no <want> <name>"` when that one is missing (`want`
/// `None`: the name is declared nowhere).
fn name_violations(decls: &[Decl], names: &[(&str, Option<&str>)]) -> Vec<String> {
    let mut out = Vec::new();
    for (name, want) in names {
        let mut found = false;
        for d in decls.iter().filter(|d| d.name == *name) {
            if !found && Some(d.kind) == *want && d.depth == 0 {
                found = true;
            } else {
                out.push(format!("{name} declared as {}", d.kind));
            }
        }
        if let (Some(kind), false) = (want, found) {
            out.push(format!("no {kind} {name}"));
        }
    }
    out
}

/// The attribute rules of `HelperEndpoint` and `Transport` (closed list): doc comments and
/// `derive(Clone)`; any other attribute or derive is one line naming it.
fn type_attr_violations(owner: &str, attrs: &[syn::Attribute], out: &mut Vec<String>) {
    for a in attrs {
        if a.path().is_ident("doc") {
            continue;
        }
        if a.path().is_ident("derive") {
            let _ = a.parse_nested_meta(|meta| {
                if !meta.path.is_ident("Clone") {
                    out.push(format!(
                        "{owner} derives {}",
                        meta.path
                            .get_ident()
                            .map_or_else(String::new, ToString::to_string)
                    ));
                }
                Ok(())
            });
            continue;
        }
        out.push(format!(
            "{owner} has attribute {}",
            a.path()
                .segments
                .last()
                .map_or_else(String::new, |s| s.ident.to_string())
        ));
    }
}

/// The type every shipped `Transport` variant must hold (G7).
const XPC_FIELD: &str = "std::sync::Arc<crate::platform::XpcConnector>";

/// [`endpoint_violations`]' `struct HelperEndpoint` rules.
fn struct_violations(s: &syn::ItemStruct, out: &mut Vec<String>) {
    type_attr_violations("HelperEndpoint", &s.attrs, out);
    if !s.generics.params.is_empty() || s.generics.where_clause.is_some() {
        out.push("HelperEndpoint is generic".to_owned());
    }
    match &s.fields {
        syn::Fields::Unnamed(f) if f.unnamed.len() == 1 => {
            let field = &f.unnamed[0];
            if !matches!(field.vis, syn::Visibility::Inherited) {
                out.push("HelperEndpoint has a public field".to_owned());
            }
            if !field.attrs.is_empty() {
                out.push("HelperEndpoint's field has an attribute".to_owned());
            }
            let ty = path_text(&field.ty);
            if ty.as_deref() != Some("Transport") {
                out.push(format!(
                    "HelperEndpoint holds {}",
                    ty.unwrap_or_else(|| "an unrecognised type".to_owned())
                ));
            }
        }
        _ => out.push("HelperEndpoint is not a one-field tuple struct".to_owned()),
    }
}

/// [`endpoint_violations`]' `enum Transport` rules.
fn enum_violations(e: &syn::ItemEnum, out: &mut Vec<String>) {
    type_attr_violations("Transport", &e.attrs, out);
    if !matches!(e.vis, syn::Visibility::Inherited) {
        out.push("Transport is not private".to_owned());
    }
    if !e.generics.params.is_empty() || e.generics.where_clause.is_some() {
        out.push("Transport is generic".to_owned());
    }
    let mut xpc = false;
    for v in e.variants.iter().filter(|v| !test_only(&v.attrs)) {
        let name = v.ident.to_string();
        if v.attrs.iter().any(|a| !a.path().is_ident("doc")) {
            out.push(format!("Transport variant {name} has a non-doc attribute"));
        }
        let field = match &v.fields {
            syn::Fields::Unnamed(f) if f.unnamed.len() == 1 => Some(&f.unnamed[0]),
            _ => None,
        };
        match field {
            Some(f) if name == "Xpc" && !xpc && v.discriminant.is_none() && f.attrs.is_empty() => {
                xpc = true;
                let ty = path_text(&f.ty);
                if ty.as_deref() != Some(XPC_FIELD) {
                    out.push(format!(
                        "Transport variant Xpc holds {}",
                        ty.unwrap_or_else(|| "an unrecognised type".to_owned())
                    ));
                }
            }
            _ => out.push(format!("Transport variant {name} outside test-connector")),
        }
    }
    if !xpc {
        out.push("no Transport variant Xpc".to_owned());
    }
}

/// The file-level `use` leaves of shipped `link.rs` (closed list, G7 b): the pinned methods
/// below resolve their names through these, so another import (a rename, a glob, a trait or a
/// macro) is refused.
const PINNED_USES: [&str; 10] = [
    "std::sync::Arc",
    "ocui_core::ipc::FrameTransport",
    "ocui_core::ipc::IpcError",
    "ocui_core::ipc::LinkEvent",
    "ocui_core::ipc::MachServiceName",
    "ocui_core::ipc::Reply",
    "ocui_core::ipc::decode_reply",
    "ocui_core::ipc::split_frame",
    "tokio::sync::mpsc",
    "super::helper_client::ClientError",
];

/// Every shipped `impl` block of `link.rs` and each of its methods (closed list, G7 b), compared
/// with the real file as parsed syntax (spans and the methods' attributes aside): an endpoint
/// dispatches only through this code. A change to `link.rs`'s shipped code is made here too.
const PINNED_IMPLS: &str = r#"
impl Transport {
    fn connector(&self) -> &dyn Connector {
        match self {
            Self::Xpc(c) => c.as_ref(),
            #[cfg(feature = "test-connector")]
            Self::Test(c) => c.as_ref(),
        }
    }
}

impl std::fmt::Debug for HelperEndpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HelperEndpoint(")?;
        f.write_str(&self.0.connector().name())?;
        f.write_str(")")
    }
}

impl HelperEndpoint {
    pub fn from_cli(cli: &crate::cli::Cli) -> Self {
        let (service, privileged) = match cli.test_mach_service() {
            Some(name) => (name.clone(), false),
            None => (MachServiceName::production(), true),
        };
        Self(Transport::Xpc(Arc::new(
            crate::platform::XpcConnector::new(service, privileged),
        )))
    }

    pub fn production() -> Self {
        let service = MachServiceName::production();
        Self(Transport::Xpc(Arc::new(
            crate::platform::XpcConnector::new(service, true),
        )))
    }

    pub fn test_service(service: MachServiceName) -> Self {
        Self(Transport::Xpc(Arc::new(
            crate::platform::XpcConnector::new(service, false),
        )))
    }

    pub fn open(&self) -> Result<Link, ClientError> {
        self.0.connector().open()
    }

    pub fn name(&self) -> String {
        self.0.connector().name()
    }
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Link(..)")
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.out.cancel();
    }
}

impl Link {
    pub fn new(out: Box<dyn FrameTransport>, inbound: mpsc::Receiver<LinkEvent>) -> Self {
        Link {
            out,
            inbound,
            replied: false,
        }
    }

    pub fn send(&self, frame: &[u8]) -> Result<(), ClientError> {
        self.out.send(frame).map_err(|_| ClientError::Closed)
    }

    pub async fn recv(&mut self) -> Result<Reply, ClientError> {
        match self.inbound.recv().await {
            Some(LinkEvent::Frame(frame)) => {
                self.replied = true;
                let body = split_frame(&frame).map_err(|_| ClientError::BadReply)?;
                decode_reply(body).map_err(|_| ClientError::BadReply)
            }
            Some(LinkEvent::Invalid) if !self.replied => Err(ClientError::NotRunning),
            Some(LinkEvent::Invalid | LinkEvent::Interrupted) | None => Err(ClientError::Closed),
            Some(LinkEvent::PeerRejected) => Err(ClientError::Refused(IpcError::PeerRejected)),
        }
    }
}
"#;

/// The test-scope methods an `impl HelperEndpoint` may hold (closed list).
const TEST_ENDPOINT_METHODS: [&str; 2] = ["new", "socket"];

/// `impl <trait> for <type>` or `impl <type>`, rendered with [`path_str`] / [`path_text`]
/// (`an unrecognised trait` / `an unrecognised type` otherwise; a negative impl gets `!`).
fn impl_desc(imp: &syn::ItemImpl) -> String {
    let ty = path_text(&imp.self_ty).unwrap_or_else(|| "an unrecognised type".to_owned());
    match &imp.trait_ {
        None => format!("impl {ty}"),
        Some((bang, path, _)) => format!(
            "impl {}{} for {ty}",
            if bang.is_some() { "!" } else { "" },
            path_str(path).unwrap_or_else(|| "an unrecognised trait".to_owned())
        ),
    }
}

/// An item's attributes, kind and name (`""` for an item without one).
fn item_info(i: &syn::Item) -> (&[syn::Attribute], &'static str, String) {
    let id = |x: &syn::Ident| x.to_string();
    match i {
        syn::Item::Const(x) => (&x.attrs, "const", id(&x.ident)),
        syn::Item::Enum(x) => (&x.attrs, "enum", id(&x.ident)),
        syn::Item::ExternCrate(x) => (&x.attrs, "extern crate", id(&x.ident)),
        syn::Item::Fn(x) => (&x.attrs, "fn", id(&x.sig.ident)),
        syn::Item::ForeignMod(x) => (&x.attrs, "extern block", String::new()),
        syn::Item::Impl(x) => (&x.attrs, "impl", String::new()),
        syn::Item::Macro(x) => (
            &x.attrs,
            "macro",
            x.ident.as_ref().map_or_else(String::new, id),
        ),
        syn::Item::Mod(x) => (&x.attrs, "mod", id(&x.ident)),
        syn::Item::Static(x) => (&x.attrs, "static", id(&x.ident)),
        syn::Item::Struct(x) => (&x.attrs, "struct", id(&x.ident)),
        syn::Item::Trait(x) => (&x.attrs, "trait", id(&x.ident)),
        syn::Item::TraitAlias(x) => (&x.attrs, "trait alias", id(&x.ident)),
        syn::Item::Type(x) => (&x.attrs, "type", id(&x.ident)),
        syn::Item::Union(x) => (&x.attrs, "union", id(&x.ident)),
        syn::Item::Use(x) => (&x.attrs, "use", String::new()),
        _ => (&[], "unknown item", String::new()),
    }
}

/// The shipped file-level items `link.rs` may hold (closed list, besides the pinned `use`s and
/// `impl`s): `(kind, name)`.
const LINK_ITEMS: [(&str, &str); 5] = [
    ("const", "LINK_QUEUE"),
    ("trait", "Connector"),
    ("struct", "HelperEndpoint"),
    ("enum", "Transport"),
    ("struct", "Link"),
];

/// One method with its attributes removed, for the comparison with the pinned text.
fn bare(f: &syn::ImplItemFn) -> syn::ImplItemFn {
    let mut f = f.clone();
    f.attrs.clear();
    f
}

/// [`PINNED_IMPLS`] parsed: `(impl_desc, its methods without attributes)`.
fn pinned_impls() -> Vec<(String, Vec<syn::ImplItemFn>)> {
    syn::parse_file(PINNED_IMPLS)
        .unwrap()
        .items
        .iter()
        .filter_map(|i| match i {
            syn::Item::Impl(imp) => Some((
                impl_desc(imp),
                imp.items
                    .iter()
                    .filter_map(|it| match it {
                        syn::ImplItem::Fn(f) => Some(bare(f)),
                        _ => None,
                    })
                    .collect(),
            )),
            _ => None,
        })
        .collect()
}

/// The `impl` rules of [`code_violations`], applied by a visitor to every `impl` at any depth.
struct ImplRules<'p> {
    pinned: &'p [(String, Vec<syn::ImplItemFn>)],
    /// The pinned methods found: `(impl_desc, name)`.
    seen: Vec<(String, String)>,
    /// The pinned blocks found.
    blocks: Vec<String>,
    /// Whether the visitor is inside a test-scope item.
    test: bool,
    out: Vec<String>,
}

impl ImplRules<'_> {
    /// One `impl` block.
    fn check(&mut self, imp: &syn::ItemImpl) {
        let desc = impl_desc(imp);
        let ty = path_text(&imp.self_ty).unwrap_or_default();
        let test = self.test || test_scope(&imp.attrs);
        if test && ty != "HelperEndpoint" && ty != "Transport" {
            return;
        }
        if !imp.generics.params.is_empty() || imp.generics.where_clause.is_some() {
            self.out.push(format!("{desc} is generic"));
        }
        if imp.unsafety.is_some() || imp.defaultness.is_some() {
            self.out.push(format!("{desc} is unsafe or default"));
        }
        for a in imp
            .attrs
            .iter()
            .filter(|a| !a.path().is_ident("doc") && !test_cfg(a))
        {
            self.out
                .push(format!("{desc} has attribute {}", attr_name(a)));
        }
        let entry = if test && imp.trait_.is_none() {
            None
        } else {
            let pinned = self.pinned;
            match pinned.iter().find(|(d, _)| *d == desc) {
                Some(e) if !test => Some(e),
                _ => {
                    self.out.push(format!("{desc} outside the pinned list"));
                    return;
                }
            }
        };
        if let Some((d, _)) = entry {
            if self.blocks.contains(d) {
                self.out.push(format!("second {desc}"));
                return;
            }
            self.blocks.push(d.clone());
        }
        for item in &imp.items {
            let syn::ImplItem::Fn(f) = item else {
                let kind = match item {
                    syn::ImplItem::Const(_) => "const",
                    syn::ImplItem::Type(_) => "type",
                    syn::ImplItem::Macro(_) => "macro",
                    _ => "unknown",
                };
                self.out.push(format!("{desc} has a {kind} item"));
                continue;
            };
            if test || test_scope(&f.attrs) {
                let name = f.sig.ident.to_string();
                if ty != "HelperEndpoint" || !TEST_ENDPOINT_METHODS.contains(&name.as_str()) {
                    self.out
                        .push(format!("{ty}::{name} outside the closed list"));
                }
            } else if let Some(entry) = entry {
                self.method(&ty, entry, f);
            }
        }
    }

    /// One shipped method of the pinned block `entry`.
    fn method(&mut self, ty: &str, entry: &(String, Vec<syn::ImplItemFn>), f: &syn::ImplItemFn) {
        let name = f.sig.ident.to_string();
        for a in f
            .attrs
            .iter()
            .filter(|a| !a.path().is_ident("doc") && !a.path().is_ident("must_use"))
        {
            self.out
                .push(format!("{ty}::{name} has attribute {}", attr_name(a)));
        }
        let Some(want) = entry.1.iter().find(|m| m.sig.ident == name) else {
            self.out
                .push(format!("{ty}::{name} outside the pinned list"));
            return;
        };
        let key = (entry.0.clone(), name.clone());
        if self.seen.contains(&key) {
            self.out.push(format!("second {ty}::{name}"));
            return;
        }
        self.seen.push(key);
        if bare(f) != *want {
            self.out
                .push(format!("{ty}::{name} differs from the pinned text"));
        }
    }
}

impl<'ast> syn::visit::Visit<'ast> for ImplRules<'_> {
    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        if !self.test {
            let name = m
                .path
                .segments
                .last()
                .map_or_else(String::new, |s| s.ident.to_string());
            self.out.push(format!("macro {name} outside test scope"));
        }
    }

    fn visit_item(&mut self, i: &'ast syn::Item) {
        let saved = self.test;
        if let syn::Item::Impl(imp) = i {
            self.check(imp);
        }
        self.test |= test_scope(item_info(i).0);
        syn::visit::visit_item(self, i);
        self.test = saved;
    }
}

/// The item and `use` rules of [`code_violations`].
fn item_violations(file: &syn::File, out: &mut Vec<String>) {
    for a in file.attrs.iter().filter(|a| !a.path().is_ident("doc")) {
        out.push(format!("link.rs has inner attribute {}", attr_name(a)));
    }
    let mut leaves = Vec::new();
    for item in &file.items {
        let (attrs, kind, name) = item_info(item);
        if test_scope(attrs) {
            continue;
        }
        match item {
            syn::Item::Impl(_) => continue,
            syn::Item::Use(u) => use_leaves(&u.tree, "", &mut leaves),
            _ if LINK_ITEMS.contains(&(kind, name.as_str())) => {}
            _ => {
                out.push(format!("item {kind} {name} outside the closed list"));
                continue;
            }
        }
        if !matches!(item, syn::Item::Struct(_) | syn::Item::Enum(_)) || name == "Link" {
            let what = if name.is_empty() {
                kind.to_owned()
            } else {
                format!("{kind} {name}")
            };
            for a in attrs.iter().filter(|a| !a.path().is_ident("doc")) {
                out.push(format!("{what} has attribute {}", attr_name(a)));
            }
        }
    }
    let leaves: Vec<String> = leaves
        .into_iter()
        .map(|(name, path)| {
            if name == "*" || path == name || path.ends_with(&format!("::{name}")) {
                path
            } else {
                format!("{path} as {name}")
            }
        })
        .collect();
    for leaf in &leaves {
        if !PINNED_USES.contains(&leaf.as_str()) {
            out.push(format!("use {leaf} outside the pinned list"));
        }
    }
    for want in PINNED_USES {
        if !leaves.iter().any(|l| l == want) {
            out.push(format!("no use {want}"));
        }
    }
}

/// [`endpoint_violations`]' rules on `link.rs`'s shipped code (G7 b, closed lists; each break is
/// one line naming it). Test scope ([`test_scope`]) is what a shipped build does not compile.
/// - the file's inner attributes are doc comments only;
/// - each shipped file-level item is a `use` whose leaves are [`PINNED_USES`] exactly, one of
///   [`LINK_ITEMS`], or an `impl`; every attribute on a shipped `use`, `const`, `trait` or
///   `struct Link` is a doc comment;
/// - every `impl` block at any depth (nested in a function, a `const` or a module included) is
///   one of [`PINNED_IMPLS`], once, outside test scope; each holds only methods, and its methods
///   are exactly the pinned ones, each once, carrying only doc and `#[must_use]` attributes and
///   equal to the pinned text; the block is not generic, `unsafe` or `default` and carries only
///   doc attributes;
/// - no macro is invoked outside test scope (any position: a macro's expansion is not read);
/// - in test scope, an `impl` of `HelperEndpoint` holds only the methods
///   [`TEST_ENDPOINT_METHODS`], an `impl` of `Transport` none, and neither type has a trait impl;
///   any other test-scope `impl` is not read.
fn code_violations(file: &syn::File, out: &mut Vec<String>) {
    use syn::visit::Visit;
    item_violations(file, out);
    let pinned = pinned_impls();
    let mut rules = ImplRules {
        pinned: &pinned,
        seen: Vec::new(),
        blocks: Vec::new(),
        test: false,
        out: Vec::new(),
    };
    rules.visit_file(file);
    out.extend(rules.out);
    for (desc, methods) in &pinned {
        for m in methods {
            let name = m.sig.ident.to_string();
            if !rules.seen.contains(&(desc.clone(), name.clone())) {
                let ty = desc.rsplit(' ').next().unwrap_or_default();
                out.push(format!("no {ty}::{name}"));
            }
        }
    }
}

/// The `link.rs` rules (G7 b, closed list; each break is one line naming it):
/// - no item-position macro anywhere (`macro_rules!` included: a macro could write a type the
///   parse doesn't see);
/// - the names `HelperEndpoint` and `Transport` are declared exactly once each, as a file-level
///   struct and a file-level enum (no alias, `use` rename, nested or second item), and `std` is
///   declared nowhere;
/// - `struct HelperEndpoint`: no generics, exactly one unnamed private field of type `Transport`,
///   attributes only doc and `derive(Clone)`;
/// - `enum Transport`: private, no generics, attributes only doc and `derive(Clone)`; every
///   variant without `#[cfg(feature = "test-connector")]` carries only doc attributes, and those
///   variants are exactly one: `Xpc(std::sync::Arc<crate::platform::XpcConnector>)`, its field
///   without attributes. Any other variant is refused;
/// - its shipped code follows [`code_violations`]: the pinned `use`s, items and `impl` blocks.
fn endpoint_violations(source: &str) -> Vec<String> {
    use syn::visit::Visit;
    struct Macros(Vec<String>);
    fn last(path: &syn::Path) -> String {
        path.segments
            .last()
            .map_or_else(String::new, |s| s.ident.to_string())
    }
    impl<'ast> Visit<'ast> for Macros {
        fn visit_item_macro(&mut self, m: &'ast syn::ItemMacro) {
            self.0.push(format!("item macro {}", last(&m.mac.path)));
        }
        fn visit_impl_item_macro(&mut self, m: &'ast syn::ImplItemMacro) {
            self.0.push(format!("impl macro {}", last(&m.mac.path)));
        }
        fn visit_trait_item_macro(&mut self, m: &'ast syn::TraitItemMacro) {
            self.0.push(format!("trait macro {}", last(&m.mac.path)));
        }
    }
    let Ok(file) = syn::parse_file(source) else {
        return vec!["link.rs does not parse".to_owned()];
    };
    let mut m = Macros(Vec::new());
    m.visit_file(&file);
    let mut out = m.0;
    out.extend(name_violations(
        &declarations(&file),
        &[
            ("HelperEndpoint", Some("struct")),
            ("Transport", Some("enum")),
            ("std", None),
        ],
    ));
    for item in &file.items {
        match item {
            syn::Item::Struct(s) if s.ident == "HelperEndpoint" => struct_violations(s, &mut out),
            syn::Item::Enum(e) if e.ident == "Transport" => enum_violations(e, &mut out),
            _ => {}
        }
    }
    code_violations(&file, &mut out);
    out
}

/// The rules of one `mod <name>;` declaration in a parent file (closed list): declared once at
/// file level, as a file module (`mod name;`), with no `#[path]` attribute, so `<name>.rs` (or
/// `<name>/mod.rs`) next to the parent is the module the compiler reads.
fn mod_decl_violations(parent: &str, name: &str) -> Vec<String> {
    let Ok(file) = syn::parse_file(parent) else {
        return vec!["parent does not parse".to_owned()];
    };
    let mut out = Vec::new();
    let mods: Vec<&syn::ItemMod> = file
        .items
        .iter()
        .filter_map(|i| match i {
            syn::Item::Mod(m) if m.ident == name => Some(m),
            _ => None,
        })
        .collect();
    if mods.len() != 1 {
        out.push(format!("mod {name} declared {} times", mods.len()));
    }
    for m in mods {
        if m.content.is_some() {
            out.push(format!("mod {name} is inline"));
        }
        if m.attrs.iter().any(|a| a.path().is_ident("path")) {
            out.push(format!("mod {name} has #[path]"));
        }
    }
    out
}

/// The rules that make `crate::platform::XpcConnector` the struct of `platform/xpc.rs`
/// (closed list): in `platform/mod.rs` the name `XpcConnector` is declared only by one file-level
/// `use xpc::XpcConnector`, and `mod xpc;` follows [`mod_decl_violations`]; in `platform/xpc.rs`
/// it is one file-level struct.
fn xpc_connector_violations(platform_mod: &str, xpc: &str) -> Vec<String> {
    let mut out = mod_decl_violations(platform_mod, "xpc");
    let (Ok(m), Ok(x)) = (syn::parse_file(platform_mod), syn::parse_file(xpc)) else {
        return vec!["platform does not parse".to_owned()];
    };
    let mut found = false;
    for d in declarations(&m)
        .iter()
        .filter(|d| d.name == "XpcConnector" || d.name == "*")
    {
        if !found && d.depth == 0 && d.path.as_deref() == Some("xpc::XpcConnector") {
            found = true;
        } else {
            out.push(format!(
                "platform declares {} as {}{}",
                d.name,
                d.kind,
                d.path
                    .as_deref()
                    .map_or_else(String::new, |p| format!(" {p}"))
            ));
        }
    }
    if !found {
        out.push("platform has no use xpc::XpcConnector".to_owned());
    }
    out.extend(name_violations(
        &declarations(&x),
        &[("XpcConnector", Some("struct"))],
    ));
    out
}

/// T18b (G7 b): over the real Agent sources, a shipped `HelperEndpoint` holds only the libxpc
/// connector: `link.rs` keeps the closed `Transport` enum and its pinned shipped code, and
/// `runtime::link` and `crate::platform::XpcConnector` are the files read here.
#[test]
fn shipped_helper_endpoint_holds_only_xpc() {
    let src = repo().join("crates/agent/src");
    let read = |rel: &str| fs::read_to_string(src.join(rel)).unwrap();
    assert_eq!(
        endpoint_violations(&read("runtime/link.rs")),
        Vec::<String>::new()
    );
    let lib = read("lib.rs");
    for name in ["runtime", "platform"] {
        assert_eq!(mod_decl_violations(&lib, name), Vec::<String>::new());
    }
    assert_eq!(
        mod_decl_violations(&read("runtime/mod.rs"), "link"),
        Vec::<String>::new()
    );
    assert_eq!(
        xpc_connector_violations(&read("platform/mod.rs"), &read("platform/xpc.rs")),
        Vec::<String>::new()
    );
}

/// The real `runtime/link.rs`.
fn real_link() -> String {
    fs::read_to_string(repo().join("crates/agent/src/runtime/link.rs")).unwrap()
}

/// `src` with `from` replaced by `to`, `from` occurring exactly once (a row whose anchor is gone
/// fails here rather than testing the unchanged file).
fn swap(src: &str, from: &str, to: &str) -> String {
    assert_eq!(src.matches(from).count(), 1, "anchor {from:?}");
    src.replacen(from, to, 1)
}

/// The real `link.rs` with `extra` items appended and `variant` added to `Transport` (the
/// positive control when both are empty).
fn link_source(variant: &str, extra: &str) -> String {
    let src = swap(
        &real_link(),
        "    Test(Arc<dyn Connector>),\n}",
        &format!("    Test(Arc<dyn Connector>),\n{variant}\n}}"),
    );
    format!("{src}\n{extra}")
}

/// T18b (G7, rule 5): each unknown construct, defined here, is refused naming it. The review's
/// seven round-1 bypass shapes build a `HelperEndpoint` outside a constructor; with the closed
/// enum each needs a `Transport` variant other than `Xpc` to hold another connector (without one
/// it does not compile), so each row adds the `Sock` variant it needs and is refused for it.
#[test]
#[allow(clippy::too_many_lines, reason = "one table row per refused construct")]
fn unknown_endpoint_constructs_are_refused() {
    assert_eq!(
        endpoint_violations(&link_source("", "")),
        Vec::<String>::new()
    );
    let sock = "Sock(std::sync::Arc<Sock>),";
    let sock_line = "Transport variant Sock outside test-connector";
    // Each shape is refused for the `Sock` variant it needs, and its new item or `impl` for the
    // closed item list and the pinned `impl` list.
    let review_shapes: [(&str, &[&str]); 7] = [
        (
            "pub static ALT: LazyLock<HelperEndpoint> = LazyLock::new(|| HelperEndpoint(Transport::Sock(Arc::new(Sock))));",
            &["item static ALT outside the closed list"],
        ),
        (
            "pub const MK: fn() -> HelperEndpoint = || HelperEndpoint(Transport::Sock(Arc::new(Sock)));",
            &["item const MK outside the closed list"],
        ),
        (
            "impl HelperEndpoint { pub fn set(&mut self, c: Arc<Sock>) { self.0 = Transport::Sock(c); } }",
            &["second impl HelperEndpoint"],
        ),
        (
            "impl HelperEndpoint { pub fn transport_mut(&mut self) -> &mut Transport { &mut self.0 } }",
            &["second impl HelperEndpoint"],
        ),
        (
            "type E = HelperEndpoint; pub fn mk() -> E { HelperEndpoint(Transport::Sock(Arc::new(Sock))) }",
            &[
                "item type E outside the closed list",
                "item fn mk outside the closed list",
            ],
        ),
        (
            "use self::HelperEndpoint as E; pub fn mk() -> E { HelperEndpoint(Transport::Sock(Arc::new(Sock))) }",
            &[
                "item fn mk outside the closed list",
                "use self::HelperEndpoint as E outside the pinned list",
            ],
        ),
        (
            "pub fn fill(out: &mut Option<HelperEndpoint>) { *out = Some(HelperEndpoint(Transport::Sock(Arc::new(Sock)))); }",
            &["item fn fill outside the closed list"],
        ),
    ];
    for (shape, more) in review_shapes {
        let mut want = vec![sock_line];
        want.extend_from_slice(more);
        assert_eq!(
            endpoint_violations(&link_source(sock, shape)),
            want,
            "{shape}"
        );
    }
    let variant_rows: [(&str, &[&str]); 9] = [
        ("Sock,", &["Transport variant Sock outside test-connector"]),
        (
            "Sock { c: Arc<dyn Connector> },",
            &["Transport variant Sock outside test-connector"],
        ),
        (
            "#[cfg(any(test, feature = \"test-connector\"))] Sock(Arc<dyn Connector>),",
            &[
                "Transport variant Sock has a non-doc attribute",
                "Transport variant Sock outside test-connector",
            ],
        ),
        (
            "#[cfg(not(feature = \"test-connector\"))] Sock(Arc<dyn Connector>),",
            &[
                "Transport variant Sock has a non-doc attribute",
                "Transport variant Sock outside test-connector",
            ],
        ),
        (
            "#[cfg(debug_assertions)] Xpc(Arc<dyn Connector>),",
            &[
                "Transport variant Xpc has a non-doc attribute",
                "Transport variant Xpc outside test-connector",
            ],
        ),
        (
            "Other(std::sync::Arc<crate::platform::XpcConnector>),",
            &["Transport variant Other outside test-connector"],
        ),
        (
            "Unknown(Box<dyn Connector>),",
            &["Transport variant Unknown outside test-connector"],
        ),
        (
            "#[cfg(feature = \"test-connector\")] Test2(Arc<dyn Connector>),",
            &[],
        ),
        (
            "#[cfg(feature = \"test-connector\")] #[cfg(test)] Test3(Arc<dyn Connector>),",
            &[],
        ),
    ];
    for (variant, want) in variant_rows {
        assert_eq!(
            endpoint_violations(&link_source(variant, "")),
            want,
            "{variant}"
        );
    }
}

/// T18b (G7 b, rule 5; review round 2 R2-F1): each change to `link.rs`'s shipped code, defined
/// here, is refused naming it. The first six rows are the review's shapes (a shipped endpoint
/// still holds `Xpc` but its dispatch opens a second transport); the rest are their siblings over
/// every dimension of [`code_violations`]: method bodies, extra or missing methods, attributes,
/// trait impls (on aliases, references, blanket and nested forms included), items and imports.
#[test]
#[allow(clippy::too_many_lines, reason = "one table row per refused change")]
fn unknown_link_code_is_refused() {
    let real = real_link();
    assert_eq!(endpoint_violations(&real), Vec::<String>::new());
    let open = "self.0.connector().open()";
    let shipped_impl = "\nimpl HelperEndpoint {\n    /// The endpoint";
    let sock_conn = "struct SockConn; impl Connector for SockConn { \
        fn open(&self) -> Result<Link, ClientError> { Err(ClientError::NotRunning) } \
        fn name(&self) -> String { String::new() } }";
    let deref = |ty: &str| {
        format!(
            "impl core::ops::Deref for {ty} {{ type Target = dyn Connector; \
             fn deref(&self) -> &Self::Target {{ self.0.connector() }} }}"
        )
    };
    let with = |src: &str, extra: &str| format!("{src}\n{extra}");
    let rows: Vec<(&str, String, &[&str])> = vec![
        (
            "R2-F1 1: open() also connects a Unix socket",
            swap(
                &real,
                open,
                "{ let _ = std::os::unix::net::UnixStream::connect(\"/var/run/ocui.sock\"); \
                 self.0.connector().open() }",
            ),
            &["HelperEndpoint::open differs from the pinned text"],
        ),
        (
            "R2-F1 2: a shipped SockConn used by open()",
            with(&swap(&real, open, "SockConn.open()"), sock_conn),
            &[
                "item struct SockConn outside the closed list",
                "HelperEndpoint::open differs from the pinned text",
                "impl Connector for SockConn outside the pinned list",
            ],
        ),
        (
            "R2-F1 3: connector() maps Xpc(_) to a static socket connector",
            with(
                &swap(
                    &real,
                    "Self::Xpc(c) => c.as_ref(),",
                    "Self::Xpc(_) => &SOCK,",
                ),
                &format!("{sock_conn} static SOCK: SockConn = SockConn;"),
            ),
            &[
                "item struct SockConn outside the closed list",
                "item static SOCK outside the closed list",
                "Transport::connector differs from the pinned text",
                "impl Connector for SockConn outside the pinned list",
            ],
        ),
        (
            "R2-F1 4: open() builds a Link over a UnixStream inline",
            with(
                &swap(
                    &real,
                    open,
                    "{ let s = std::os::unix::net::UnixStream::connect(\"/var/run/ocui.sock\")\
                     .map_err(|_| ClientError::NotRunning)?; \
                     let (_tx, rx) = mpsc::channel(LINK_QUEUE); \
                     Ok(Link::new(Box::new(Out(s)), rx)) }",
                ),
                "struct Out(std::os::unix::net::UnixStream); impl FrameTransport for Out { \
                 fn send(&self, _: &[u8]) -> Result<(), ocui_core::ipc::LinkClosed> { Ok(()) } \
                 fn cancel(&self) {} }",
            ),
            &[
                "item struct Out outside the closed list",
                "HelperEndpoint::open differs from the pinned text",
                "impl FrameTransport for Out outside the pinned list",
            ],
        ),
        (
            "R2-F1 5: Deref<Target = dyn Connector> for HelperEndpoint",
            with(&real, &deref("HelperEndpoint")),
            &["impl core::ops::Deref for HelperEndpoint outside the pinned list"],
        ),
        (
            "R2-F1 6: test_socket without its cfg, used by open()",
            swap(
                &swap(
                    &real,
                    "#[cfg(feature = \"test-connector\")]\npub mod test_socket",
                    "pub mod test_socket",
                ),
                open,
                "test_socket::SocketConnector { path: ocui_core::ipc::SocketPath::production() }\
                 .open()",
            ),
            &[
                "item mod test_socket outside the closed list",
                "HelperEndpoint::open differs from the pinned text",
                "impl FrameTransport for SocketOut outside the pinned list",
                "impl Connector for SocketConnector outside the pinned list",
            ],
        ),
        (
            "Deref for &HelperEndpoint",
            with(&real, &deref("&HelperEndpoint")),
            &["impl core::ops::Deref for an unrecognised type outside the pinned list"],
        ),
        (
            "Deref for an alias of HelperEndpoint",
            with(&real, &format!("type E = HelperEndpoint; {}", deref("E"))),
            &[
                "item type E outside the closed list",
                "impl core::ops::Deref for E outside the pinned list",
            ],
        ),
        (
            "Deref for Transport, nested in LINK_QUEUE's initialiser",
            swap(
                &real,
                "ocui_core::ipc::SUBSCRIBER_QUEUE + 4;",
                &format!(
                    "{{ {} ocui_core::ipc::SUBSCRIBER_QUEUE + 4 }};",
                    deref("Transport")
                ),
            ),
            &["impl core::ops::Deref for Transport outside the pinned list"],
        ),
        (
            "a trait impl on HelperEndpoint in test scope",
            with(&real, &format!("#[cfg(test)] {}", deref("HelperEndpoint"))),
            &["impl core::ops::Deref for HelperEndpoint outside the pinned list"],
        ),
        (
            "a blanket impl",
            with(
                &real,
                "trait Evil { fn open(&self); } impl<T> Evil for T { fn open(&self) {} }",
            ),
            &[
                "item trait Evil outside the closed list",
                "impl Evil for T is generic",
                "impl Evil for T outside the pinned list",
            ],
        ),
        (
            "an inherent impl on dyn Connector",
            with(&real, "impl dyn Connector { pub fn open_sock(&self) {} }"),
            &["impl an unrecognised type outside the pinned list"],
        ),
        (
            "unsafe impl Send for HelperEndpoint",
            with(&real, "unsafe impl Send for HelperEndpoint {}"),
            &[
                "impl Send for HelperEndpoint is unsafe or default",
                "impl Send for HelperEndpoint outside the pinned list",
            ],
        ),
        (
            "a negative impl",
            with(&real, "impl !Sync for HelperEndpoint {}"),
            &["impl !Sync for HelperEndpoint outside the pinned list"],
        ),
        (
            "a second impl Transport",
            with(&real, "impl Transport { fn other(&self) {} }"),
            &["second impl Transport"],
        ),
        (
            "an extra method in the shipped impl",
            swap(
                &real,
                shipped_impl,
                "\nimpl HelperEndpoint {\n    pub fn open_sock(&self) {}\n    /// The endpoint",
            ),
            &["HelperEndpoint::open_sock outside the pinned list"],
        ),
        (
            "a const item in the shipped impl",
            swap(
                &real,
                shipped_impl,
                "\nimpl HelperEndpoint {\n    const X: u8 = 0;\n    /// The endpoint",
            ),
            &["impl HelperEndpoint has a const item"],
        ),
        (
            "a test-scope method other than new / socket in the shipped impl",
            swap(
                &real,
                shipped_impl,
                "\nimpl HelperEndpoint {\n    #[cfg(test)] pub fn evil(&self) {}\n    /// The endpoint",
            ),
            &["HelperEndpoint::evil outside the closed list"],
        ),
        (
            "a test-scope impl HelperEndpoint with another method",
            with(
                &real,
                "#[cfg(feature = \"test-connector\")] impl HelperEndpoint { pub fn open_sock(&self) {} }",
            ),
            &["HelperEndpoint::open_sock outside the closed list"],
        ),
        (
            "a test-scope impl Transport",
            with(&real, "#[cfg(test)] impl Transport { fn x(&self) {} }"),
            &["Transport::x outside the closed list"],
        ),
        (
            "a cfg on a pinned method",
            swap(
                &real,
                "    pub fn open(&self)",
                "    #[cfg(not(test))]\n    pub fn open(&self)",
            ),
            &["HelperEndpoint::open has attribute cfg"],
        ),
        (
            "a cfg on the shipped impl block",
            swap(
                &real,
                shipped_impl,
                "\n#[cfg(not(test))]\nimpl HelperEndpoint {\n    /// The endpoint",
            ),
            &["impl HelperEndpoint has attribute cfg"],
        ),
        (
            "a pinned method removed",
            swap(
                &real,
                "    /// What the endpoint reaches, for messages.\n    #[must_use]\n    pub fn name(&self) -> String {\n        self.0.connector().name()\n    }\n",
                "",
            ),
            &["no HelperEndpoint::name"],
        ),
        (
            "from_cli with a per-user lookup in every build",
            swap(
                &real,
                "(MachServiceName::production(), true)",
                "(MachServiceName::production(), false)",
            ),
            &["HelperEndpoint::from_cli differs from the pinned text"],
        ),
        (
            "Debug for HelperEndpoint changed",
            swap(&real, "\"HelperEndpoint(\"", "\"Endpoint(\""),
            &["HelperEndpoint::fmt differs from the pinned text"],
        ),
        (
            "a macro in Debug for HelperEndpoint",
            swap(
                &real,
                "f.write_str(\"HelperEndpoint(\")?;",
                "write!(f, \"HelperEndpoint(\")?;",
            ),
            &[
                "HelperEndpoint::fmt differs from the pinned text",
                "macro write outside test scope",
            ],
        ),
        (
            "a statement macro in LINK_QUEUE's initialiser",
            swap(
                &real,
                "ocui_core::ipc::SUBSCRIBER_QUEUE + 4;",
                "{ evil!(); ocui_core::ipc::SUBSCRIBER_QUEUE + 4 };",
            ),
            &["macro evil outside test scope"],
        ),
        (
            "Link::send also connects a Unix socket",
            swap(
                &real,
                "self.out.send(frame).map_err(|_| ClientError::Closed)",
                "{ let _ = std::os::unix::net::UnixStream::connect(\"/x\"); \
                 self.out.send(frame).map_err(|_| ClientError::Closed) }",
            ),
            &["Link::send differs from the pinned text"],
        ),
        (
            "Link::new changed",
            swap(&real, "replied: false", "replied: true"),
            &["Link::new differs from the pinned text"],
        ),
        (
            "an extra import",
            with(&real, "use std::os::unix::net::UnixStream;"),
            &["use std::os::unix::net::UnixStream outside the pinned list"],
        ),
        (
            "an import swapped",
            swap(
                &real,
                "\nuse tokio::sync::mpsc;",
                "\nuse crate::evil::mpsc;",
            ),
            &[
                "use crate::evil::mpsc outside the pinned list",
                "no use tokio::sync::mpsc",
            ],
        ),
        (
            "an import renamed",
            swap(
                &real,
                "decode_reply, split_frame,",
                "decode_reply, decode_reply as split_frame,",
            ),
            &[
                "use ocui_core::ipc::decode_reply as split_frame outside the pinned list",
                "no use ocui_core::ipc::split_frame",
            ],
        ),
        (
            "a glob import",
            with(&real, "use crate::evil::*;"),
            &["use crate::evil::* outside the pinned list"],
        ),
        (
            "a cfg on a pinned import",
            swap(
                &real,
                "\nuse std::sync::Arc;",
                "\n#[cfg(not(test))]\nuse std::sync::Arc;",
            ),
            &["use has attribute cfg"],
        ),
        (
            "a cfg on the Connector trait",
            swap(
                &real,
                "\npub trait Connector",
                "\n#[cfg(not(test))]\npub trait Connector",
            ),
            &["trait Connector has attribute cfg"],
        ),
        (
            "a file module, an extern crate and a free fn",
            with(&real, "mod evil; extern crate evil2; pub fn f() {}"),
            &[
                "item mod evil outside the closed list",
                "item extern crate evil2 outside the closed list",
                "item fn f outside the closed list",
            ],
        ),
        (
            "an inner attribute",
            swap(
                &real,
                "\nuse std::sync::Arc;",
                "\n#![no_implicit_prelude]\nuse std::sync::Arc;",
            ),
            &["link.rs has inner attribute no_implicit_prelude"],
        ),
        (
            "positive control: test-scope items and impls of other types are not read",
            with(
                &real,
                "#[cfg(test)] struct X; #[cfg(test)] impl core::ops::Deref for X { \
                 type Target = u8; fn deref(&self) -> &u8 { &0 } } \
                 #[cfg(test)] fn helper() {}",
            ),
            &[],
        ),
    ];
    for (label, src, want) in rows {
        assert_eq!(endpoint_violations(&src), want, "{label}");
    }
}

/// T18b (G7, rule 5): each unknown `Transport` enum shape, defined here, is refused naming it.
#[test]
fn unknown_transport_sources_are_refused() {
    let enum_ = |head: &str, xpc: &str| {
        let src = swap(
            &real_link(),
            "#[derive(Clone)]\nenum Transport {",
            &format!("{head} {{"),
        );
        swap(&src, &format!("Xpc({XPC_FIELD}),"), &format!("Xpc({xpc}),"))
    };
    let xpc = XPC_FIELD;
    let source_rows: [(String, &[&str]); 9] = [
        (
            enum_("enum Transport", "Arc<crate::platform::XpcConnector>"),
            &["Transport variant Xpc holds Arc<crate::platform::XpcConnector>"],
        ),
        (
            enum_("enum Transport", "std::sync::Arc<dyn Connector>"),
            &["Transport variant Xpc holds an unrecognised type"],
        ),
        (
            enum_("enum Transport", "std::sync::Arc<crate::platform::Sock>"),
            &["Transport variant Xpc holds std::sync::Arc<crate::platform::Sock>"],
        ),
        (
            enum_("pub enum Transport", xpc),
            &["Transport is not private"],
        ),
        (enum_("enum Transport<C>", xpc), &["Transport is generic"]),
        (
            enum_("#[derive(Clone, Default)] enum Transport", xpc),
            &["Transport derives Default"],
        ),
        (
            enum_("#[rewrite] enum Transport", xpc),
            &["Transport has attribute rewrite"],
        ),
        (
            swap(
                &real_link(),
                &format!("Xpc({XPC_FIELD}),"),
                "Sock(Arc<Sock>),",
            ),
            &[
                "Transport variant Sock outside test-connector",
                "no Transport variant Xpc",
            ],
        ),
        (
            swap(
                &real_link(),
                "HelperEndpoint(Transport)",
                "HelperEndpoint(pub Transport)",
            ),
            &["HelperEndpoint has a public field"],
        ),
    ];
    for (src, want) in source_rows {
        assert_eq!(endpoint_violations(&src), want, "{want:?}");
    }
}

/// T18b (G7, rule 5): each unknown `HelperEndpoint` field, name or macro shape, defined here, is
/// refused naming it.
#[test]
fn unknown_endpoint_names_are_refused() {
    let source_rows: [(String, &[&str]); 9] = [
        (
            swap(
                &real_link(),
                "HelperEndpoint(Transport)",
                "HelperEndpoint(Arc<dyn Connector>)",
            ),
            &["HelperEndpoint holds an unrecognised type"],
        ),
        (
            swap(
                &real_link(),
                "HelperEndpoint(Transport)",
                "HelperEndpoint(Transport, Option<Arc<dyn Connector>>)",
            ),
            &["HelperEndpoint is not a one-field tuple struct"],
        ),
        (
            swap(
                &real_link(),
                "HelperEndpoint(Transport);",
                "HelperEndpoint { t: Transport }",
            ),
            &["HelperEndpoint is not a one-field tuple struct"],
        ),
        (
            swap(
                &real_link(),
                "HelperEndpoint(Transport)",
                "HelperEndpoint<T>(Transport, T)",
            ),
            &[
                "HelperEndpoint is generic",
                "HelperEndpoint is not a one-field tuple struct",
            ],
        ),
        (
            swap(
                &real_link(),
                "#[derive(Clone)]\npub struct HelperEndpoint",
                "#[derive(Clone, Default)]\npub struct HelperEndpoint",
            ),
            &["HelperEndpoint derives Default"],
        ),
        (
            link_source("", "type Transport = Arc<dyn Connector>;"),
            &[
                "Transport declared as type",
                "item type Transport outside the closed list",
            ],
        ),
        (
            link_source(
                "",
                "use crate::evil::Sock as Transport; mod std {} fn f() { struct HelperEndpoint; }",
            ),
            &[
                "HelperEndpoint declared as struct",
                "Transport declared as use",
                "std declared as mod",
                "item mod std outside the closed list",
                "item fn f outside the closed list",
                "use crate::evil::Sock as Transport outside the pinned list",
            ],
        ),
        (
            link_source(
                "",
                "macro_rules! m { () => {} } impl HelperEndpoint { m!(); } trait T { m!(); }",
            ),
            &[
                "item macro macro_rules",
                "impl macro m",
                "trait macro m",
                "item macro m outside the closed list",
                "item trait T outside the closed list",
                "macro macro_rules outside test scope",
                "second impl HelperEndpoint",
                "macro m outside test scope",
                "macro m outside test scope",
            ],
        ),
        ("fn f() {".to_owned(), &["link.rs does not parse"]),
    ];
    for (src, want) in source_rows {
        assert_eq!(endpoint_violations(&src), want, "{want:?}");
    }
}

/// T18b (G7, rule 5): each unknown module declaration or `XpcConnector` re-export, defined here,
/// is refused naming it.
#[test]
fn unknown_module_shapes_are_refused() {
    let mod_rows: [(&str, &[&str]); 5] = [
        ("pub mod link;", &[]),
        (
            "#[path = \"evil.rs\"] pub mod link;",
            &["mod link has #[path]"],
        ),
        ("pub mod link {}", &["mod link is inline"]),
        ("mod other;", &["mod link declared 0 times"]),
        (
            "mod link; #[cfg(test)] mod link;",
            &["mod link declared 2 times"],
        ),
    ];
    for (parent, want) in mod_rows {
        assert_eq!(mod_decl_violations(parent, "link"), want, "{parent}");
    }
    let xpc_struct = "pub struct XpcConnector { service: S }";
    let platform_rows: [(&str, &str, &[&str]); 6] = [
        ("mod xpc; pub use xpc::XpcConnector;", xpc_struct, &[]),
        (
            "mod xpc; mod sock; pub use sock::Sock as XpcConnector;",
            xpc_struct,
            &[
                "platform declares XpcConnector as use sock::Sock",
                "platform has no use xpc::XpcConnector",
            ],
        ),
        (
            "mod xpc; pub use xpc::XpcConnector; pub use sock::*;",
            xpc_struct,
            &["platform declares * as use sock::*"],
        ),
        (
            "mod xpc; pub use xpc::XpcConnector; pub struct XpcConnector;",
            xpc_struct,
            &["platform declares XpcConnector as struct"],
        ),
        (
            "mod xpc; pub use xpc::XpcConnector;",
            "pub use super::sock::Sock as XpcConnector;",
            &["XpcConnector declared as use", "no struct XpcConnector"],
        ),
        (
            "#[path = \"sock.rs\"] mod xpc; pub use xpc::XpcConnector;",
            xpc_struct,
            &["mod xpc has #[path]"],
        ),
    ];
    for (platform, xpc_rs, want) in platform_rows {
        assert_eq!(
            xpc_connector_violations(platform, xpc_rs),
            want,
            "{platform}"
        );
    }
}

/// T18b (G7 a, rule 5): each unknown manifest shape, defined here, is refused naming it.
#[test]
fn unknown_manifest_shapes_are_refused() {
    let manifest = |features: &str| -> toml::Table {
        format!(
            "[features]\n{features}\n[dev-dependencies]\nagent = {{ path = \".\", features = [\"test-connector\"] }}\n"
        )
        .parse()
        .unwrap()
    };
    assert_eq!(
        test_connector_violations(&manifest("test-connector = []")),
        Vec::<String>::new()
    );
    let toml_rows = [
        (
            manifest("test-connector = []\ndefault = [\"test-connector\"]"),
            "feature default names test-connector",
        ),
        (
            manifest("test-connector = []\nperf-selftest = [\"test-connector\"]"),
            "feature perf-selftest names test-connector",
        ),
        (manifest(""), "feature test-connector is None, not []"),
    ];
    for (m, want) in toml_rows {
        assert_eq!(test_connector_violations(&m), [want]);
    }
    let normal: toml::Table = "[features]\ntest-connector = []\n[dependencies]\nagent = { path = \".\", features = [\"test-connector\"] }\n"
        .parse()
        .unwrap();
    assert_eq!(test_connector_violations(&normal).len(), 1);
}

/// The keys `.cargo/config.toml` may hold (closed list, task 030.02 G4): top level `env`, and
/// under it `MACOSX_DEPLOYMENT_TARGET`.
const CARGO_CONFIG_TOP: [&str; 1] = ["env"];
const CARGO_CONFIG_ENV: [&str; 1] = ["MACOSX_DEPLOYMENT_TARGET"];

/// Every `rustflags` key at any depth under `table`, as dotted paths.
fn rustflags_paths(table: &toml::Table, prefix: &str, out: &mut Vec<String>) {
    for (key, value) in table {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        if key == "rustflags" {
            out.push(path.clone());
        }
        if let Some(t) = value.as_table() {
            rustflags_paths(t, &path, out);
        }
    }
}

/// G4 (task 030.02, AC 5): the breaks of a parsed `.cargo/config.toml` (`None`: the file is
/// absent, which passes), one line each: `rustflags at <path>` for every `rustflags` key at any
/// depth; `key <path> outside the allow-list` for every top-level key but `env`, every `env` key
/// but `MACOSX_DEPLOYMENT_TARGET`, and an `env` that is not a table.
fn cargo_config_violations(config: Option<&toml::Table>) -> Vec<String> {
    let Some(config) = config else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut flags = Vec::new();
    rustflags_paths(config, "", &mut flags);
    out.extend(flags.into_iter().map(|p| format!("rustflags at {p}")));
    for (key, value) in config {
        if !CARGO_CONFIG_TOP.contains(&key.as_str()) {
            out.push(format!("key {key} outside the allow-list"));
            continue;
        }
        let Some(env) = value.as_table() else {
            out.push(format!("key {key} outside the allow-list"));
            continue;
        };
        for name in env.keys() {
            if !CARGO_CONFIG_ENV.contains(&name.as_str()) {
                out.push(format!("key {key}.{name} outside the allow-list"));
            }
        }
    }
    out
}

/// T14 (task 030.02, AC 5, G4): each shape, defined here as TOML text, gets exactly its lines.
#[test]
fn cargo_config_violations_table() {
    let rows: [(&str, &[&str]); 12] = [
        (
            "[build]\nrustflags = \"--cfg x\"\n",
            &[
                "rustflags at build.rustflags",
                "key build outside the allow-list",
            ],
        ),
        (
            "[build]\nrustflags = [\"--cfg\", \"feature=\\\"test-connector\\\"\"]\n",
            &[
                "rustflags at build.rustflags",
                "key build outside the allow-list",
            ],
        ),
        (
            "[target.aarch64-apple-darwin]\nrustflags = [\"--cfg\", \"x\"]\n",
            &[
                "rustflags at target.aarch64-apple-darwin.rustflags",
                "key target outside the allow-list",
            ],
        ),
        (
            "[target.'cfg(target_os = \"macos\")']\nrustflags = \"--cfg x\"\n",
            &[
                "rustflags at target.cfg(target_os = \"macos\").rustflags",
                "key target outside the allow-list",
            ],
        ),
        (
            "[profile.release]\nrustflags = [\"--cfg\", \"x\"]\n",
            &[
                "rustflags at profile.release.rustflags",
                "key profile outside the allow-list",
            ],
        ),
        (
            "[env]\nRUSTFLAGS = \"--cfg x\"\n",
            &["key env.RUSTFLAGS outside the allow-list"],
        ),
        (
            "[env]\nCARGO_ENCODED_RUSTFLAGS = \"--cfg\"\n",
            &["key env.CARGO_ENCODED_RUSTFLAGS outside the allow-list"],
        ),
        (
            "[zz_test_defined_table]\nx = 1\n",
            &["key zz_test_defined_table outside the allow-list"],
        ),
        (
            "[build]\nrustc-wrapper = \"/tmp/w\"\n",
            &["key build outside the allow-list"],
        ),
        ("env = 1\n", &["key env outside the allow-list"]),
        (
            "[env]\nMACOSX_DEPLOYMENT_TARGET = { value = \"13.0\", force = true }\n",
            &[],
        ),
        ("", &[]),
    ];
    for (text, want) in rows {
        let config: toml::Table = text.parse().unwrap();
        assert_eq!(cargo_config_violations(Some(&config)), want, "{text}");
    }
    assert_eq!(cargo_config_violations(None), Vec::<String>::new());
}

/// T14b (task 030.02, AC 5, G4): the repo's `.cargo/config.toml` passes; the legacy
/// `.cargo/config` and any `crates/*/.cargo` directory (cargo reads both) do not exist.
#[test]
fn cargo_config_holds_no_rustflags() {
    let path = repo().join(".cargo/config.toml");
    let config: Option<toml::Table> = path
        .exists()
        .then(|| fs::read_to_string(&path).unwrap().parse().unwrap());
    assert_eq!(
        cargo_config_violations(config.as_ref()),
        Vec::<String>::new()
    );
    assert!(
        !repo().join(".cargo/config").exists(),
        "legacy .cargo/config"
    );
    for member in fs::read_dir(repo().join("crates")).unwrap() {
        let dir = member.unwrap().path().join(".cargo");
        assert!(!dir.exists(), "{}", dir.display());
    }
}

/// The licences a bundled font may carry (closed list, task 045) and the file of the text the
/// `## Fonts` section must hold for each; any other licence is refused.
const FONT_LICENCES: [(&str, &str); 2] = [
    ("OFL-1.1", "Inter-OFL.txt"),
    ("MIT", "emoji-icon-font-mit-license.txt"),
];

/// The `## Fonts` section of `header` (up to the next level-2 heading).
fn fonts_section(header: &str) -> Option<String> {
    let mut lines = header.lines().skip_while(|l| *l != "## Fonts");
    lines.next()?;
    let body: Vec<&str> = lines.take_while(|l| !l.starts_with("## ")).collect();
    Some(body.join("\n") + "\n")
}

/// Checks each `*.ttf` in `assets` against the `## Fonts` section of `header` (module docs).
fn check_font_notices(assets: &Path, header: &str) -> Result<(), String> {
    let section = fonts_section(header).ok_or("no ## Fonts section")?;
    let rows: Vec<Vec<String>> = section
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| ---") && !l.starts_with("| Font file"))
        .map(|l| {
            l.trim_matches('|')
                .split(" | ")
                .map(|c| c.trim().to_owned())
                .collect()
        })
        .collect();
    let mut fonts: Vec<String> = fs::read_dir(assets)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| Path::new(n).extension().is_some_and(|x| x == "ttf"))
        .collect();
    fonts.sort();
    if fonts.is_empty() {
        return Err("no font file".into());
    }
    for font in &fonts {
        let row = rows
            .iter()
            .find(|r| r.first() == Some(font))
            .ok_or(format!("{font}: no row"))?;
        let licence = row.get(3).ok_or(format!("{font}: no licence cell"))?;
        let (_, text_file) = FONT_LICENCES
            .iter()
            .find(|(l, _)| l == licence)
            .ok_or(format!("{font}: licence {licence} is not allowed"))?;
        let text = fs::read_to_string(assets.join(text_file)).map_err(|e| e.to_string())?;
        if !section.contains(&text) {
            return Err(format!("{font}: the section lacks the text of {text_file}"));
        }
    }
    Ok(())
}

/// Task 045 (ADR 0019, F5): every bundled font has a notice row with an allowed licence and
/// that licence's full text; an unknown font, a missing text and another licence are refused.
#[test]
fn bundled_fonts_have_notices() {
    let assets = repo().join("crates/agent/assets");
    let header = fs::read_to_string(repo().join("packaging/third-party-header.md")).unwrap();
    assert_eq!(check_font_notices(&assets, &header), Ok(()));
    for f in ["inter-regular.ttf", "inter-semibold.ttf", "icons.ttf"] {
        assert!(assets.join(f).is_file(), "{f}");
    }

    let copy = tempfile::tempdir().unwrap();
    for e in fs::read_dir(&assets).unwrap() {
        let e = e.unwrap();
        fs::copy(e.path(), copy.path().join(e.file_name())).unwrap();
    }
    assert_eq!(check_font_notices(copy.path(), &header), Ok(()));
    // A font file the table doesn't name (defined here, unknown to the checker).
    fs::write(copy.path().join("zz-test-font.ttf"), b"x").unwrap();
    assert_eq!(
        check_font_notices(copy.path(), &header),
        Err("zz-test-font.ttf: no row".into())
    );
    fs::remove_file(copy.path().join("zz-test-font.ttf")).unwrap();
    // The OFL text missing from the section.
    let ofl = fs::read_to_string(assets.join("Inter-OFL.txt")).unwrap();
    let stripped = header.replace(&ofl, "");
    assert!(
        check_font_notices(copy.path(), &stripped)
            .unwrap_err()
            .contains("lacks the text of Inter-OFL.txt")
    );
    // A licence outside the closed list.
    let other = header.replace(
        "| inter-regular.ttf | Inter Regular (subset) | 4.1 | OFL-1.1 |",
        "| inter-regular.ttf | Inter Regular (subset) | 4.1 | GPL-3.0 |",
    );
    assert_ne!(other, header);
    assert_eq!(
        check_font_notices(copy.path(), &other),
        Err("inter-regular.ttf: licence GPL-3.0 is not allowed".into())
    );
    // No section at all.
    assert_eq!(
        check_font_notices(copy.path(), "# x\n"),
        Err("no ## Fonts section".into())
    );
}
