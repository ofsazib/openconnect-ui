//! Task 017's build settings, read with their own parsers: both Mac targets in
//! `rust-toolchain.toml`, the forced macOS 13.0 deployment target in `.cargo/config.toml`, and
//! the `perf-selftest` feature kept out of the product (not default, enabled by no member, and
//! `make bundle`'s cargo line passes no feature flag). Task 024: the event loop's builder chain
//! turns winit's default app menu off (read with `syn`), and the core crate does not depend on
//! `global-hotkey`. Task 030.01 (G7): the `test-connector` feature stays out of the product
//! (Cargo.toml read as TOML) and `HelperEndpoint`'s only constructor outside it and outside
//! `#[cfg(test)]` is `from_cli` (read with `syn` over the crate's module tree).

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

/// Whether `attrs` hold exactly `#[cfg(test)]` or exactly `#[cfg(feature = "test-connector")]`
/// (the two skipped shapes; any other `cfg`, `cfg(any(test, ..))` included, is scanned).
fn skipped(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        if !a.path().is_ident("cfg") {
            return false;
        }
        let Ok(list) = a.meta.require_list() else {
            return false;
        };
        let tokens = list.tokens.to_string();
        tokens == "test" || tokens == "feature = \"test-connector\""
    })
}

/// Whether a path segment anywhere in `ty` is `HelperEndpoint` (or `Self`, inside an impl for it).
fn names_endpoint(ty: &syn::Type, self_is_endpoint: bool) -> bool {
    struct Seg(bool, bool);
    impl<'ast> syn::visit::Visit<'ast> for Seg {
        fn visit_path_segment(&mut self, s: &'ast syn::PathSegment) {
            if s.ident == "HelperEndpoint" || (self.1 && s.ident == "Self") {
                self.0 = true;
            }
            syn::visit::visit_path_segment(self, s);
        }
    }
    let mut v = Seg(false, self_is_endpoint);
    syn::visit::Visit::visit_type(&mut v, ty);
    v.0
}

fn returns_endpoint(sig: &syn::Signature, self_is_endpoint: bool) -> bool {
    match &sig.output {
        syn::ReturnType::Default => false,
        syn::ReturnType::Type(_, ty) => names_endpoint(ty, self_is_endpoint),
    }
}

/// Collects the functions (free, inherent, trait, nested in bodies) whose return type names
/// `HelperEndpoint` (or `Self` inside an impl for it), skipping only [`skipped`] items, and the
/// `mod name;` declarations it must follow.
#[derive(Default)]
struct Constructors {
    found: Vec<String>,
    in_endpoint_impl: bool,
    mods: Vec<(String, Option<String>)>,
}

impl<'ast> syn::visit::Visit<'ast> for Constructors {
    fn visit_item(&mut self, i: &'ast syn::Item) {
        let attrs: &[syn::Attribute] = match i {
            syn::Item::Fn(x) => &x.attrs,
            syn::Item::Impl(x) => &x.attrs,
            syn::Item::Mod(x) => &x.attrs,
            syn::Item::Trait(x) => &x.attrs,
            syn::Item::Struct(x) => &x.attrs,
            syn::Item::Enum(x) => &x.attrs,
            syn::Item::Const(x) => &x.attrs,
            syn::Item::Static(x) => &x.attrs,
            syn::Item::Use(x) => &x.attrs,
            syn::Item::Macro(x) => &x.attrs,
            _ => &[],
        };
        if skipped(attrs) {
            return;
        }
        syn::visit::visit_item(self, i);
    }

    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        if m.content.is_none() {
            let path = m.attrs.iter().find_map(|a| {
                if !a.path().is_ident("path") {
                    return None;
                }
                match &a.meta {
                    syn::Meta::NameValue(nv) => match &nv.value {
                        syn::Expr::Lit(syn::ExprLit {
                            lit: syn::Lit::Str(s),
                            ..
                        }) => Some(s.value()),
                        _ => None,
                    },
                    _ => None,
                }
            });
            self.mods.push((m.ident.to_string(), path));
        }
        syn::visit::visit_item_mod(self, m);
    }

    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        let was = self.in_endpoint_impl;
        self.in_endpoint_impl = names_endpoint(&i.self_ty, false);
        syn::visit::visit_item_impl(self, i);
        self.in_endpoint_impl = was;
    }

    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        if skipped(&f.attrs) {
            return;
        }
        if returns_endpoint(&f.sig, self.in_endpoint_impl) {
            self.found.push(f.sig.ident.to_string());
        }
        let was = self.in_endpoint_impl;
        self.in_endpoint_impl = false;
        syn::visit::visit_impl_item_fn(self, f);
        self.in_endpoint_impl = was;
    }

    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        if returns_endpoint(&f.sig, false) {
            self.found.push(f.sig.ident.to_string());
        }
        let was = self.in_endpoint_impl;
        self.in_endpoint_impl = false;
        syn::visit::visit_item_fn(self, f);
        self.in_endpoint_impl = was;
    }

    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        if skipped(&f.attrs) {
            return;
        }
        if returns_endpoint(&f.sig, false) {
            self.found.push(f.sig.ident.to_string());
        }
        syn::visit::visit_trait_item_fn(self, f);
    }
}

fn constructors_in(source: &str) -> Result<Constructors, String> {
    use syn::visit::Visit as _;
    let file = syn::parse_file(source).map_err(|e| e.to_string())?;
    let mut c = Constructors::default();
    c.visit_file(&file);
    Ok(c)
}

/// Walks the module tree from `root` (lib.rs or main.rs), following `mod name;` declarations
/// that [`skipped`] does not skip; returns every reached file and the constructors found.
fn walk_crate(src: &Path, root: &str, reached: &mut Vec<PathBuf>, found: &mut Vec<String>) {
    let mut queue = vec![src.join(root)];
    while let Some(file) = queue.pop() {
        let text = fs::read_to_string(&file).unwrap();
        let c = constructors_in(&text).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        found.extend(c.found);
        let name = file.file_stem().unwrap().to_str().unwrap();
        let dir = file.parent().unwrap();
        let child_dir = if matches!(name, "lib" | "main" | "mod") {
            dir.to_path_buf()
        } else {
            dir.join(name)
        };
        for (m, path) in c.mods {
            let next = match path {
                Some(p) => dir.join(p),
                None if child_dir.join(format!("{m}.rs")).exists() => {
                    child_dir.join(format!("{m}.rs"))
                }
                None => child_dir.join(&m).join("mod.rs"),
            };
            assert!(next.exists(), "{}: mod {m} not found", file.display());
            queue.push(next);
        }
        reached.push(file);
    }
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The `link.rs` rules (closed list): `HelperEndpoint`'s fields are all private, its derives are
/// a subset of `{Clone}`, and the file holds no item-position macro invocation (`macro_rules!`
/// included) anywhere.
fn link_violations(source: &str) -> Vec<String> {
    use syn::visit::Visit;
    struct V(Vec<String>);
    impl<'ast> Visit<'ast> for V {
        fn visit_item_macro(&mut self, m: &'ast syn::ItemMacro) {
            self.0.push(format!(
                "item macro {}",
                m.mac
                    .path
                    .segments
                    .last()
                    .map(|s| s.ident.to_string())
                    .unwrap_or_default()
            ));
        }
        fn visit_impl_item_macro(&mut self, m: &'ast syn::ImplItemMacro) {
            self.0.push(format!(
                "impl macro {}",
                m.mac
                    .path
                    .segments
                    .last()
                    .map(|s| s.ident.to_string())
                    .unwrap_or_default()
            ));
        }
        fn visit_item_struct(&mut self, s: &'ast syn::ItemStruct) {
            if s.ident == "HelperEndpoint" {
                for f in &s.fields {
                    if !matches!(f.vis, syn::Visibility::Inherited) {
                        self.0.push("HelperEndpoint has a public field".to_owned());
                    }
                }
                for a in &s.attrs {
                    if a.path().is_ident("derive") {
                        let _ = a.parse_nested_meta(|meta| {
                            if !meta.path.is_ident("Clone") {
                                self.0.push(format!(
                                    "HelperEndpoint derives {}",
                                    meta.path
                                        .get_ident()
                                        .map(ToString::to_string)
                                        .unwrap_or_default()
                                ));
                            }
                            Ok(())
                        });
                    }
                }
            }
            syn::visit::visit_item_struct(self, s);
        }
    }
    let Ok(file) = syn::parse_file(source) else {
        return vec!["link.rs does not parse".to_owned()];
    };
    let mut v = V(Vec::new());
    v.visit_file(&file);
    if !source.contains("struct HelperEndpoint") {
        v.0.push("no struct HelperEndpoint".to_owned());
    }
    v.0
}

/// T18b (G7 b, c): over the real Agent sources, the non-test `HelperEndpoint` constructors are
/// exactly `{from_cli}`, every `.rs` file under `src` is reached from `lib.rs` / `main.rs` (none
/// is left unscanned), and `link.rs` keeps its field private, derives only `Clone` and holds no
/// macro.
#[test]
fn helper_endpoint_constructors_are_only_from_cli() {
    let src = repo().join("crates/agent/src");
    let (mut reached, mut found) = (Vec::new(), Vec::new());
    walk_crate(&src, "lib.rs", &mut reached, &mut found);
    walk_crate(&src, "main.rs", &mut reached, &mut found);
    found.sort();
    found.dedup();
    assert_eq!(found, ["from_cli"]);
    let mut all = Vec::new();
    rs_files(&src, &mut all);
    // Files reached only through a skipped `mod` (test modules) are compiled only in tests.
    let mut test_only = Vec::new();
    for f in &all {
        if !reached.contains(f) {
            test_only.push(f.clone());
        }
    }
    for f in &test_only {
        let name = f.file_name().unwrap().to_str().unwrap();
        assert!(
            name.ends_with("_tests.rs") || name == "tests.rs",
            "{} is not reached from lib.rs or main.rs",
            f.display()
        );
    }
    let link = fs::read_to_string(src.join("runtime/link.rs")).unwrap();
    assert_eq!(link_violations(&link), Vec::<String>::new());
}

/// T18b (G7, rule 5): each unknown construct, defined here, is refused naming it; the two
/// skipped `cfg` shapes are the positive control.
#[test]
fn unknown_endpoint_constructs_are_refused() {
    let found = |src: &str| constructors_in(src).unwrap().found;
    let rows: [(&str, &[&str]); 7] = [
        (
            "impl HelperEndpoint { pub fn sneaky() -> Self { todo!() } }",
            &["sneaky"],
        ),
        ("fn f() -> Result<HelperEndpoint, E> { todo!() }", &["f"]),
        (
            "#[cfg(any(test, debug_assertions))] fn g() -> HelperEndpoint { todo!() }",
            &["g"],
        ),
        (
            "fn outer() { fn inner() -> HelperEndpoint { todo!() } }",
            &["inner"],
        ),
        (
            "impl Default for HelperEndpoint { fn default() -> Self { todo!() } }",
            &["default"],
        ),
        (
            "#[cfg(test)] fn t() -> HelperEndpoint { todo!() } #[cfg(feature = \"test-connector\")] impl HelperEndpoint { fn new() -> Self { todo!() } }",
            &[],
        ),
        (
            "#[cfg(not(test))] mod m { fn h() -> Option<HelperEndpoint> { None } }",
            &["h"],
        ),
    ];
    for (src, want) in rows {
        assert_eq!(found(src), want, "{src}");
    }
    let link_rows = [
        (
            "macro_rules! m { () => {} } struct HelperEndpoint(Arc<dyn Connector>);",
            "item macro macro_rules",
        ),
        (
            "pub struct HelperEndpoint(pub Arc<dyn Connector>);",
            "HelperEndpoint has a public field",
        ),
        (
            "#[derive(Clone, Default)] struct HelperEndpoint(Arc<dyn Connector>);",
            "HelperEndpoint derives Default",
        ),
        (
            "struct HelperEndpoint(Arc<dyn Connector>); impl HelperEndpoint { m!(); }",
            "impl macro m",
        ),
    ];
    for (src, want) in link_rows {
        assert_eq!(link_violations(src), [want], "{src}");
    }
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
