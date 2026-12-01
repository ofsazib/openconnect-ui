//! T55b: the Helper's tests run two other members' binaries, and its manifest says so (the
//! `test-related` selection reads `test-uses-bins`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[test]
fn helper_test_uses_bins_names_agent_and_fake() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    let doc: toml::Table = toml::from_str(&text).unwrap();
    let uses: Vec<&str> = doc["package"]["metadata"]["app"]["test-uses-bins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(uses, ["agent", "ocui-test-support"]);
}

fn workspace_toml(name: &str) -> toml::Table {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(name);
    toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// T16 (AC4, D1): the team id is written once, empty in this checkout, and compiled in as the
/// build's policy (a dev build).
#[test]
fn team_id_is_empty_and_compiled_in() {
    let doc = workspace_toml("Cargo.toml");
    let team = doc["workspace"]["metadata"]["app"]["team-id"]
        .as_str()
        .unwrap();
    assert_eq!(team, ocui_core::TEAM_ID);
    assert_eq!(team, "");
    assert_eq!(
        ocui_core::ipc::BUILD_SIGNATURE_POLICY,
        ocui_core::ipc::SignaturePolicy::DevBuild
    );
}

/// The `path` of each entry of `key` (an array of tables) in `doc`, sorted; `[]` when absent.
fn ban_paths(doc: &toml::Table, key: &str) -> Vec<String> {
    let mut v: Vec<String> =
        doc.get(key)
            .and_then(toml::Value::as_array)
            .map_or_else(Vec::new, |a| {
                a.iter()
                    .map(|e| e["path"].as_str().unwrap().to_owned())
                    .collect()
            });
    v.sort();
    v
}

/// The four `security-framework` pid and path bans of task 030 (root file).
const SECURITY_FRAMEWORK_BANS: [&str; 4] = [
    "security_framework::os::macos::code_signing::GuestAttributes::set_other",
    "security_framework::os::macos::code_signing::GuestAttributes::set_pid",
    "security_framework::os::macos::code_signing::SecCode::path",
    "security_framework::os::macos::code_signing::SecStaticCode::from_path",
];

/// Task 043's tray-menu fence (root file, closed list): the types.
const TRAY_MENU_TYPES: [&str; 4] = [
    "tray_icon::TrayIconAttributes",
    "tray_icon::menu::Menu",
    "tray_icon::menu::Submenu",
    "tray_icon::menu::SubmenuBuilder",
];

/// Task 043's tray-menu fence (root file, closed list): the methods.
const TRAY_MENU_METHODS: [&str; 15] = [
    "tray_icon::TrayIcon::new",
    "tray_icon::TrayIcon::set_menu",
    "tray_icon::TrayIcon::show_menu",
    "tray_icon::TrayIcon::with_id",
    "tray_icon::TrayIconBuilder::with_menu",
    "tray_icon::menu::ContextMenu::show_context_menu_for_nsview",
    "tray_icon::menu::Menu::new",
    "tray_icon::menu::Menu::with_id",
    "tray_icon::menu::Menu::with_id_and_items",
    "tray_icon::menu::Menu::with_items",
    "tray_icon::menu::Submenu::new",
    "tray_icon::menu::Submenu::with_id",
    "tray_icon::menu::Submenu::with_id_and_items",
    "tray_icon::menu::Submenu::with_items",
    "tray_icon::menu::SubmenuBuilder::build",
];

/// `a` and `b` joined and sorted.
fn sorted<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<&'a str> {
    let mut v: Vec<&str> = a.iter().chain(b).copied().collect();
    v.sort_unstable();
    v
}

/// T17 (task 030, kept by 030.02): the root clippy.toml refuses exactly the four
/// `security-framework` pid and path lookups, each with a task 030 reason; the two socket-only
/// entries are gone with the socket; task 043 adds the tray-menu fence (its 4 types and 15
/// methods, each with a task 043 reason).
#[test]
fn root_clippy_bans_pid_and_path_lookups() {
    let doc = workspace_toml("clippy.toml");
    assert_eq!(
        ban_paths(&doc, "disallowed-methods"),
        sorted(&SECURITY_FRAMEWORK_BANS, &TRAY_MENU_METHODS)
    );
    assert_eq!(ban_paths(&doc, "disallowed-types"), TRAY_MENU_TYPES);
    for key in ["disallowed-types", "disallowed-methods"] {
        for e in doc[key].as_array().unwrap() {
            let path = e["path"].as_str().unwrap();
            let want = if path.starts_with("tray_icon::") {
                "task 043: "
            } else {
                "task 030: "
            };
            assert!(e["reason"].as_str().unwrap().starts_with(want), "{e:?}");
            assert!(e.get("allow-invalid").is_none(), "{e:?}");
        }
    }
}

/// T1 (task 030.02, AC 1): `crates/helper/clippy.toml` holds every key of the root file with an
/// equal value (except the two ban lists), every root method and type ban (with
/// `allow-invalid = true`: the Helper links neither `security-framework` nor tray-icon), and
/// exactly the Helper's 5 Unix-socket types and 11 binding functions, each with a task 030.02
/// reason.
#[test]
fn helper_clippy_toml_bans_unix_socket_binding() {
    let root = workspace_toml("clippy.toml");
    let helper = workspace_toml("crates/helper/clippy.toml");
    for (key, value) in &root {
        if key == "disallowed-methods" || key == "disallowed-types" {
            continue;
        }
        assert_eq!(
            helper.get(key),
            Some(value),
            "{key} differs from the root file"
        );
    }
    for key in helper.keys() {
        let ban_list = key == "disallowed-methods" || key == "disallowed-types";
        assert!(
            ban_list || root.contains_key(key),
            "{key}: a key the root file does not have"
        );
    }
    let types = [
        "std::os::unix::net::UnixDatagram",
        "std::os::unix::net::UnixListener",
        "tokio::net::UnixDatagram",
        "tokio::net::UnixListener",
        "tokio::net::UnixSocket",
    ];
    let socket_methods = [
        "nix::sys::socket::bind",
        "nix::sys::socket::listen",
        "std::os::unix::net::UnixDatagram::bind",
        "std::os::unix::net::UnixDatagram::bind_addr",
        "std::os::unix::net::UnixListener::bind",
        "std::os::unix::net::UnixListener::bind_addr",
        "tokio::net::UnixDatagram::bind",
        "tokio::net::UnixDatagram::from_std",
        "tokio::net::UnixListener::bind",
        "tokio::net::UnixListener::from_std",
        "tokio::net::UnixSocket::bind",
    ];
    let types = sorted(&types, &TRAY_MENU_TYPES);
    assert_eq!(ban_paths(&helper, "disallowed-types"), types);
    let root_methods = sorted(&SECURITY_FRAMEWORK_BANS, &TRAY_MENU_METHODS);
    let methods = sorted(&socket_methods, &root_methods);
    assert_eq!(ban_paths(&helper, "disallowed-methods"), methods);
    for key in ["disallowed-types", "disallowed-methods"] {
        for e in helper[key].as_array().unwrap() {
            let path = e["path"].as_str().unwrap();
            let reason = e["reason"].as_str().unwrap();
            let tray = TRAY_MENU_TYPES.contains(&path) || TRAY_MENU_METHODS.contains(&path);
            let root_entry = SECURITY_FRAMEWORK_BANS.contains(&path) || tray;
            if root_entry {
                let want = if tray { "task 043: " } else { "task 030: " };
                assert!(reason.starts_with(want), "{path}");
                assert_eq!(
                    e.get("allow-invalid"),
                    Some(&toml::Value::Boolean(true)),
                    "{path}"
                );
            } else {
                assert!(reason.starts_with("task 030.02: "), "{path}");
                assert!(e.get("allow-invalid").is_none(), "{path}");
            }
        }
    }
    for path in ban_paths(&root, "disallowed-methods") {
        assert!(methods.contains(&path.as_str()), "root ban {path} missing");
    }
    for path in ban_paths(&root, "disallowed-types") {
        assert!(
            types.contains(&path.as_str()),
            "root type ban {path} missing"
        );
    }
}
