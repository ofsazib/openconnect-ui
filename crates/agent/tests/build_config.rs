//! Task 017's build settings, read with their own parsers: both Mac targets in
//! `rust-toolchain.toml`, the forced macOS 13.0 deployment target in `.cargo/config.toml`, and
//! the `perf-selftest` feature kept out of the product (not default, enabled by no member, and
//! `make bundle`'s cargo line passes no feature flag). Task 024: the event loop's builder chain
//! turns winit's default app menu off (read with `syn`), and the core crate does not depend on
//! `global-hotkey`. Task 030.01 (G7): the `test-connector` feature stays out of the product
//! (Cargo.toml read as TOML), and outside it a `HelperEndpoint` holds only the libxpc
//! `XpcConnector` (`runtime/link.rs`'s closed `Transport` enum and the module declarations that
//! name it, read with `syn`).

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
    // Task 030.01: the one `agent` dependency is the Agent's own dev-dependency self-entry that
    // turns `test-connector` on (G7).
    for p in packages {
        for dep in p["dependencies"].as_array().unwrap() {
            if dep["name"] == "agent" {
                assert_eq!(p["name"], "agent", "{} depends on agent", p["name"]);
                assert_eq!(dep["kind"], "dev", "{dep}");
                assert_eq!(
                    dep["features"],
                    serde_json::json!(["test-connector"]),
                    "{dep}"
                );
            }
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
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && a.meta
                .require_list()
                .is_ok_and(|l| l.tokens.to_string() == "feature = \"test-connector\"")
    })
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
    let mut out = String::new();
    if p.path.leading_colon.is_some() {
        out.push_str("::");
    }
    for (i, seg) in p.path.segments.iter().enumerate() {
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

/// Every name the items of `file` introduce, at any depth (inline modules and function bodies
/// included): structs, enums, unions, type aliases, traits, functions, consts, statics, modules,
/// `extern crate`, `macro_rules!` and each `use` leaf (its rename when renamed).
fn declarations(file: &syn::File) -> Vec<Decl> {
    use syn::visit::Visit;
    struct V {
        out: Vec<Decl>,
        depth: usize,
    }
    fn uses(tree: &syn::UseTree, prefix: &str, depth: usize, out: &mut Vec<Decl>) {
        let join = |s: &str| {
            if prefix.is_empty() {
                s.to_owned()
            } else {
                format!("{prefix}::{s}")
            }
        };
        match tree {
            syn::UseTree::Path(p) => uses(&p.tree, &join(&p.ident.to_string()), depth, out),
            syn::UseTree::Name(n) => out.push(Decl {
                name: n.ident.to_string(),
                kind: "use",
                depth,
                path: Some(join(&n.ident.to_string())),
            }),
            syn::UseTree::Rename(r) => out.push(Decl {
                name: r.rename.to_string(),
                kind: "use",
                depth,
                path: Some(join(&r.ident.to_string())),
            }),
            syn::UseTree::Glob(_) => out.push(Decl {
                name: "*".to_owned(),
                kind: "use",
                depth,
                path: Some(join("*")),
            }),
            syn::UseTree::Group(g) => {
                for t in &g.items {
                    uses(t, prefix, depth, out);
                }
            }
        }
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
                    uses(&x.tree, "", self.depth, &mut self.out);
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
///   without attributes. Any other variant is refused.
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
/// connector: `link.rs` keeps the closed `Transport` enum, `runtime::link` and
/// `crate::platform::XpcConnector` are the files read here.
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

/// The `link.rs` shape the rules accept, with `extra` items appended and `variant` added to
/// `Transport` (the positive control when both are empty).
fn link_source(variant: &str, extra: &str) -> String {
    format!(
        "use std::sync::Arc;
         #[derive(Clone)] pub struct HelperEndpoint(Transport);
         #[derive(Clone)] enum Transport {{
             /// doc
             Xpc(std::sync::Arc<crate::platform::XpcConnector>),
             #[cfg(feature = \"test-connector\")] Test(Arc<dyn Connector>),
             {variant}
         }}
         {extra}"
    )
}

/// T18b (G7, rule 5): each unknown construct, defined here, is refused naming it. The review's
/// seven round-1 bypass shapes build a `HelperEndpoint` outside a constructor; with the closed
/// enum each needs a `Transport` variant other than `Xpc` to hold another connector (without one
/// it does not compile), so each row adds the `Sock` variant it needs and is refused for it.
#[test]
fn unknown_endpoint_constructs_are_refused() {
    assert_eq!(
        endpoint_violations(&link_source("", "")),
        Vec::<String>::new()
    );
    let sock = "Sock(std::sync::Arc<Sock>),";
    let refused_sock = ["Transport variant Sock outside test-connector"];
    let review_shapes = [
        "pub static ALT: LazyLock<HelperEndpoint> = LazyLock::new(|| HelperEndpoint(Transport::Sock(Arc::new(Sock))));",
        "pub const MK: fn() -> HelperEndpoint = || HelperEndpoint(Transport::Sock(Arc::new(Sock)));",
        "impl HelperEndpoint { pub fn set(&mut self, c: Arc<Sock>) { self.0 = Transport::Sock(c); } }",
        "impl HelperEndpoint { pub fn transport_mut(&mut self) -> &mut Transport { &mut self.0 } }",
        "type E = HelperEndpoint; pub fn mk() -> E { HelperEndpoint(Transport::Sock(Arc::new(Sock))) }",
        "use self::HelperEndpoint as E; pub fn mk() -> E { HelperEndpoint(Transport::Sock(Arc::new(Sock))) }",
        "pub fn fill(out: &mut Option<HelperEndpoint>) { *out = Some(HelperEndpoint(Transport::Sock(Arc::new(Sock)))); }",
    ];
    for shape in review_shapes {
        assert_eq!(
            endpoint_violations(&link_source(sock, shape)),
            refused_sock,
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

/// T18b (G7, rule 5): each unknown `Transport` enum shape, defined here, is refused naming it.
#[test]
fn unknown_transport_sources_are_refused() {
    let enum_ = |head: &str, xpc: &str| {
        format!("#[derive(Clone)] pub struct HelperEndpoint(Transport); {head} {{ Xpc({xpc}) }}")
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
            "pub struct HelperEndpoint(Transport); enum Transport { Sock(Arc<Sock>) }".to_owned(),
            &[
                "Transport variant Sock outside test-connector",
                "no Transport variant Xpc",
            ],
        ),
        (
            link_source("", "")
                .replace("HelperEndpoint(Transport)", "HelperEndpoint(pub Transport)"),
            &["HelperEndpoint has a public field"],
        ),
    ];
    for (src, want) in source_rows {
        assert_eq!(endpoint_violations(&src), want, "{src}");
    }
}

/// T18b (G7, rule 5): each unknown `HelperEndpoint` field, name or macro shape, defined here, is
/// refused naming it.
#[test]
fn unknown_endpoint_names_are_refused() {
    let source_rows: [(String, &[&str]); 9] = [
        (
            link_source("", "").replace(
                "HelperEndpoint(Transport)",
                "HelperEndpoint(Arc<dyn Connector>)",
            ),
            &["HelperEndpoint holds an unrecognised type"],
        ),
        (
            link_source("", "").replace(
                "HelperEndpoint(Transport)",
                "HelperEndpoint(Transport, Option<Arc<dyn Connector>>)",
            ),
            &["HelperEndpoint is not a one-field tuple struct"],
        ),
        (
            link_source("", "").replace(
                "HelperEndpoint(Transport);",
                "HelperEndpoint { t: Transport }",
            ),
            &["HelperEndpoint is not a one-field tuple struct"],
        ),
        (
            link_source("", "").replace(
                "HelperEndpoint(Transport)",
                "HelperEndpoint<T>(Transport, T)",
            ),
            &[
                "HelperEndpoint is generic",
                "HelperEndpoint is not a one-field tuple struct",
            ],
        ),
        (
            link_source("", "").replace(
                "#[derive(Clone)] pub struct",
                "#[derive(Clone, Default)] pub struct",
            ),
            &["HelperEndpoint derives Default"],
        ),
        (
            link_source("", "type Transport = Arc<dyn Connector>;"),
            &["Transport declared as type"],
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
            ],
        ),
        (
            link_source(
                "",
                "macro_rules! m { () => {} } impl HelperEndpoint { m!(); } trait T { m!(); }",
            ),
            &["item macro macro_rules", "impl macro m", "trait macro m"],
        ),
        ("fn f() {".to_owned(), &["link.rs does not parse"]),
    ];
    for (src, want) in source_rows {
        assert_eq!(endpoint_violations(&src), want, "{src}");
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
