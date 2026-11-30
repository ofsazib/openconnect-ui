//! Reads the bundle id and the team id from the workspace manifest (`[workspace.metadata.app]
//! bundle-id` and `team-id`, the one place each is written) and hands them to the crate as
//! `OCUI_BUNDLE_ID` and `OCUI_TEAM_ID`. The team id is empty (a dev build) or exactly 10 of
//! `A-Z0-9`; any other value fails the build.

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
    let app = doc
        .get("workspace")
        .and_then(|w| w.get("metadata"))
        .and_then(|m| m.get("app"));
    let id = app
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
    let team = app
        .and_then(|a| a.get("team-id"))
        .and_then(toml::Value::as_str)
        .unwrap_or_else(|| {
            fail("[workspace.metadata.app] team-id is missing from the workspace Cargo.toml (\"\" for a dev build)")
        });
    let team_valid = team.is_empty()
        || (team.len() == 10
            && team
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
    if !team_valid {
        fail("team-id must be empty or exactly 10 characters of A-Z and 0-9");
    }
    println!("cargo:rustc-env=OCUI_TEAM_ID={team}");
}

fn fail(why: &str) -> ! {
    eprintln!("ocui-core build: {why}");
    std::process::exit(1);
}
