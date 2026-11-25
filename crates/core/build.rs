//! Reads the bundle id from the workspace manifest (`[workspace.metadata.app] bundle-id`, the one
//! place it is written) and hands it to the crate as `OCUI_BUNDLE_ID`.

use std::path::Path;

fn main() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
        .unwrap_or_else(|_| fail("CARGO_MANIFEST_DIR is not set"));
    let root = Path::new(&manifest_dir).join("../../Cargo.toml");
    println!("cargo:rerun-if-changed={}", root.display());
    let text = std::fs::read_to_string(&root)
        .unwrap_or_else(|e| fail(&format!("cannot read {}: {e}", root.display())));
    let doc: toml::Table = toml::from_str(&text)
        .unwrap_or_else(|e| fail(&format!("cannot parse {}: {e}", root.display())));
    let id = doc
        .get("workspace")
        .and_then(|w| w.get("metadata"))
        .and_then(|m| m.get("app"))
        .and_then(|a| a.get("bundle-id"))
        .and_then(toml::Value::as_str)
        .unwrap_or_else(|| {
            fail("[workspace.metadata.app] bundle-id is missing from the workspace Cargo.toml")
        });
    let valid = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-');
    if !valid {
        fail("bundle-id may only hold a-z, 0-9, '.' and '-'");
    }
    println!("cargo:rustc-env=OCUI_BUNDLE_ID={id}");
}

fn fail(why: &str) -> ! {
    eprintln!("ocui-core build: {why}");
    std::process::exit(1);
}
