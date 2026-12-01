//! The Profile store over a temp directory (task 001 plan T29, T40–T55).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use ocui_core::profile::{
    FILE_NAME, Field, FieldError, LoadError, MAX_PROFILES, ProfileId, ProfileInput, ProfileStore,
    Reason, StoreError, TEMP_FILE_NAME,
};

fn input(name: &str) -> ProfileInput {
    ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com".into(),
        username: "user".into(),
        ..ProfileInput::default()
    }
}

fn private_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

fn mode(p: &Path) -> u32 {
    fs::metadata(p).unwrap().permissions().mode() & 0o777
}

fn file(dir: &Path) -> Vec<u8> {
    fs::read(dir.join(FILE_NAME)).unwrap()
}

fn listing(dir: &Path) -> Vec<String> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn not_unique() -> StoreError {
    StoreError::Invalid(FieldError::new(Field::Name, Reason::NotUnique))
}

#[test]
fn added_profile_reloads_equal_with_private_modes() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    let id = store.add(&input("Work")).unwrap();
    let reopened = ProfileStore::open(dir.path());
    assert_eq!(reopened.list(), store.list());
    assert_eq!(reopened.get(id).unwrap().fields().name().as_str(), "Work");
    assert_eq!(
        reopened.get(id).unwrap().fields().server_url().as_str(),
        "https://vpn.example.com"
    );
    assert_eq!(mode(&dir.path().join(FILE_NAME)), 0o600);
    assert_eq!(mode(dir.path()), 0o700);
}

#[test]
fn missing_file_loads_empty_and_first_save_creates_it() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    assert_eq!(store.list(), &[]);
    assert!(store.load_error().is_none());
    assert!(!dir.path().join(FILE_NAME).exists());
    store.add(&input("Work")).unwrap();
    assert_eq!(mode(&dir.path().join(FILE_NAME)), 0o600);
}

#[test]
fn second_name_differing_only_in_case_is_refused() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    store.add(&input("Work")).unwrap();
    let before = file(dir.path());
    assert_eq!(store.add(&input("work")), Err(not_unique()));
    assert_eq!(file(dir.path()), before);
    assert_eq!(store.list().len(), 1);
}

#[test]
fn duplicate_names_copy_then_copy_n_with_new_v4_id() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    let mut work = input("Work");
    work.auth_group = Some("Staff".into());
    work.reconnect_timeout_secs = Some(60);
    let id = store.add(&work).unwrap();
    let copies: Vec<String> = (0..3)
        .map(|_| {
            let new = store.duplicate(id).unwrap();
            assert_ne!(new, id);
            assert_eq!(new.uuid().get_version_num(), 4);
            let p = store.get(new).unwrap();
            let src = store.get(id).unwrap();
            assert_eq!(p.fields().server_url(), src.fields().server_url());
            assert_eq!(p.fields().auth_group(), src.fields().auth_group());
            assert_eq!(p.fields().options(), src.fields().options());
            p.fields().name().as_str().to_owned()
        })
        .collect();
    assert_eq!(copies, ["Work copy", "Work copy 2", "Work copy 3"]);
    assert_eq!(ProfileStore::open(dir.path()).list(), store.list());

    let long = store.add(&input(&"é".repeat(64))).unwrap();
    let copy = store.duplicate(long).unwrap();
    let name = store.get(copy).unwrap().fields().name().as_str().to_owned();
    assert_eq!(name, format!("{} copy", "é".repeat(59)));
    assert_eq!(name.chars().count(), 64);
    let second = store.duplicate(long).unwrap();
    let name2 = store
        .get(second)
        .unwrap()
        .fields()
        .name()
        .as_str()
        .to_owned();
    assert_eq!(name2, format!("{} copy 2", "é".repeat(57)));

    let other = store.add(&input("Home")).unwrap();
    store.add(&input("HOME COPY")).unwrap();
    let c = store.duplicate(other).unwrap();
    assert_eq!(
        store.get(c).unwrap().fields().name().as_str(),
        "Home copy 2"
    );
}

#[test]
fn update_keeps_id_and_checks_names() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    let id = store.add(&input("Work")).unwrap();
    let home = store.add(&input("Home")).unwrap();
    let mut changed = input("WORK");
    changed.username = "other".into();
    store.update(id, &changed).unwrap();
    let p = store.get(id).unwrap();
    assert_eq!(p.id(), id);
    assert_eq!(p.fields().name().as_str(), "WORK");
    assert_eq!(p.fields().username().as_str(), "other");
    assert_eq!(ProfileStore::open(dir.path()).list(), store.list());
    let before = file(dir.path());
    assert_eq!(store.update(home, &input("work")), Err(not_unique()));
    let missing = ProfileId::new_v4();
    assert_eq!(
        store.update(missing, &input("X")),
        Err(StoreError::NotFound(missing))
    );
    let mut bad = input("Y");
    bad.server_url = "http://h".into();
    assert_eq!(
        store.update(id, &bad),
        Err(StoreError::Invalid(FieldError::new(
            Field::ServerUrl,
            Reason::Scheme
        )))
    );
    assert_eq!(file(dir.path()), before);
}

#[test]
fn delete_removes_exactly_that_profile() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    let a = store.add(&input("A")).unwrap();
    let b = store.add(&input("B")).unwrap();
    store.delete(a).unwrap();
    assert!(store.get(a).is_none());
    let reopened = ProfileStore::open(dir.path());
    assert_eq!(reopened.list().len(), 1);
    assert_eq!(reopened.list()[0].id(), b);
    let before = file(dir.path());
    assert_eq!(store.delete(a), Err(StoreError::NotFound(a)));
    assert_eq!(file(dir.path()), before);
}

#[test]
fn at_cap_add_and_duplicate_refused_update_delete_work() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    let ids: Vec<_> = (0..MAX_PROFILES)
        .map(|i| store.add(&input(&format!("P{i}"))).unwrap())
        .collect();
    assert_eq!(store.list().len(), 100);
    let before = file(dir.path());
    assert_eq!(store.add(&input("P100")), Err(StoreError::TooManyProfiles));
    assert_eq!(store.duplicate(ids[0]), Err(StoreError::TooManyProfiles));
    assert_eq!(file(dir.path()), before);
    store.update(ids[1], &input("Renamed")).unwrap();
    store.delete(ids[2]).unwrap();
    assert_eq!(store.list().len(), 99);
    store.add(&input("P100")).unwrap();
    assert_eq!(ProfileStore::open(dir.path()).list().len(), 100);
}

const ID: &str = "3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f";

fn valid_text() -> String {
    format!(
        "schema_version = 1\n\n[[profile]]\nid = \"{ID}\"\nname = \"Work\"\nserver_url = \"https://markerhost.example\"\nusername = \"markeruser\"\n"
    )
}

fn bad_files() -> Vec<(&'static str, String, LoadError)> {
    vec![
        (
            "corrupt",
            "schema_version = 1\n[[profile]\n".to_owned(),
            LoadError::Syntax { line: Some(2) },
        ),
        (
            // Task 032: 5 is now read; 6 is the first unsupported version.
            "schema 6",
            valid_text().replace("schema_version = 1", "schema_version = 6"),
            LoadError::UnsupportedSchemaVersion { line: 1 },
        ),
        (
            "schema 0",
            valid_text().replace("schema_version = 1", "schema_version = 0"),
            LoadError::UnsupportedSchemaVersion { line: 1 },
        ),
        (
            // Guard 3 (task 020): a failing v1 migration (`auth` is not a v1 key).
            "v1 with auth",
            format!("{}auth = \"sso\"\n", valid_text()),
            LoadError::UnknownKey {
                line: 8,
                key: Some("auth".into()),
            },
        ),
        (
            // T8 (task 025): a failing v2 migration (`routing` is not a v2 key).
            "v2 with routing",
            format!(
                "{}routing = {{ mode = \"server\" }}\n",
                valid_text().replace("schema_version = 1", "schema_version = 2")
            ),
            LoadError::UnknownKey {
                line: 8,
                key: Some("routing".into()),
            },
        ),
        (
            // T8 (task 026): a failing v3 migration (`dns` is not a v3 key).
            "v3 with dns",
            format!(
                "{}dns = {{ mode = \"server\" }}\n",
                valid_text().replace("schema_version = 1", "schema_version = 3")
            ),
            LoadError::UnknownKey {
                line: 8,
                key: Some("dns".into()),
            },
        ),
        (
            // T8 (task 026): a v4 Profile with a refused DNS server.
            "v4 with a refused server",
            format!(
                "{}dns = {{ mode = \"custom\", servers = [\"127.0.0.1\"] }}\n",
                valid_text().replace("schema_version = 1", "schema_version = 4")
            ),
            LoadError::Invalid {
                line: 8,
                id: Some(ProfileId::parse(ID).unwrap()),
                field: ocui_core::profile::Field::DnsServers,
                reason: ocui_core::profile::Reason::Reserved,
            },
        ),
        (
            // T8 (task 025): a v3 Profile with a refused route.
            "v3 with a refused route",
            format!(
                "{}routing = {{ extra = [\"127.0.0.0/8\"] }}\n",
                valid_text().replace("schema_version = 1", "schema_version = 3")
            ),
            LoadError::Invalid {
                line: 8,
                id: Some(ProfileId::parse(ID).unwrap()),
                field: ocui_core::profile::Field::RoutingExtra,
                reason: ocui_core::profile::Reason::Reserved,
            },
        ),
        (
            "v1 with a bad server",
            valid_text().replace("https://markerhost.example", "http://markerhost.example"),
            LoadError::Invalid {
                line: 6,
                id: Some(ProfileId::parse(ID).unwrap()),
                field: ocui_core::profile::Field::ServerUrl,
                reason: ocui_core::profile::Reason::Scheme,
            },
        ),
        (
            "unknown key",
            format!("{}password = \"markeruser\"\n", valid_text()),
            LoadError::UnknownKey {
                line: 8,
                key: Some("password".into()),
            },
        ),
    ]
}

#[test]
fn failed_load_makes_every_write_read_only() {
    for (what, text, want) in bad_files() {
        let dir = private_dir();
        fs::write(dir.path().join(FILE_NAME), &text).unwrap();
        let mut store = ProfileStore::open(dir.path());
        assert_eq!(store.load_error(), Some(&want), "{what}");
        let shown = want.to_string();
        assert!(shown.contains("line"), "{shown}");
        assert!(!shown.contains("markerhost") && !shown.contains("markeruser"));
        assert_eq!(store.list(), &[]);
        let id = ProfileId::parse(ID).unwrap();
        assert!(store.get(id).is_none());
        let listing_before = listing(dir.path());
        assert_eq!(
            store.add(&input("New")),
            Err(StoreError::ReadOnly),
            "{what}"
        );
        assert_eq!(store.update(id, &input("New")), Err(StoreError::ReadOnly));
        assert_eq!(store.delete(id), Err(StoreError::ReadOnly));
        assert_eq!(store.duplicate(id), Err(StoreError::ReadOnly));
        assert_eq!(
            store.add_many(&[input("New")]),
            Err(StoreError::ReadOnly),
            "{what}"
        );
        assert_eq!(store.add_many(&[]), Err(StoreError::ReadOnly), "{what}");
        assert_eq!(file(dir.path()), text.as_bytes(), "{what}");
        assert_eq!(listing(dir.path()), listing_before);
        assert!(!dir.path().join(TEMP_FILE_NAME).exists());

        fs::write(dir.path().join(FILE_NAME), valid_text()).unwrap();
        store.reload().unwrap();
        assert!(store.load_error().is_none());
        assert_eq!(store.list().len(), 1);
        store.add(&input("New")).unwrap();
    }
}

#[test]
fn reload_failure_keeps_file_and_turns_read_only() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    store.add(&input("Work")).unwrap();
    let bad = "schema_version = 6\n";
    fs::write(dir.path().join(FILE_NAME), bad).unwrap();
    assert_eq!(
        store.reload(),
        Err(LoadError::UnsupportedSchemaVersion { line: 1 })
    );
    assert_eq!(store.add(&input("X")), Err(StoreError::ReadOnly));
    assert_eq!(file(dir.path()), bad.as_bytes());
}

#[test]
fn oversize_file_is_refused_before_parse() {
    let dir = private_dir();
    let path = dir.path().join(FILE_NAME);
    // T10 (task 026): the cap is `MAX_FILE_BYTES` (2 MiB); one byte past it is refused.
    let cap = usize::try_from(ocui_core::profile::MAX_FILE_BYTES).unwrap();
    fs::write(&path, vec![b'['; cap + 1]).unwrap();
    let store = ProfileStore::open(dir.path());
    assert_eq!(store.load_error(), Some(&LoadError::TooLarge));
    let mut exact = valid_text().into_bytes();
    exact.push(b'#');
    exact.resize(cap, b'x');
    fs::write(&path, &exact).unwrap();
    assert_eq!(ProfileStore::open(dir.path()).list().len(), 1);
    exact.push(b'x');
    fs::write(&path, &exact).unwrap();
    assert_eq!(
        ProfileStore::open(dir.path()).load_error(),
        Some(&LoadError::TooLarge)
    );
}

#[test]
fn stray_temp_file_is_ignored_then_replaced() {
    let dir = private_dir();
    fs::write(dir.path().join(FILE_NAME), valid_text()).unwrap();
    fs::write(dir.path().join(TEMP_FILE_NAME), "garbage [[[").unwrap();
    let mut store = ProfileStore::open(dir.path());
    assert!(store.load_error().is_none());
    assert_eq!(store.list().len(), 1);
    store.add(&input("New")).unwrap();
    assert!(!dir.path().join(TEMP_FILE_NAME).exists());
    assert_eq!(ProfileStore::open(dir.path()).list().len(), 2);
}

#[test]
fn planted_temp_symlink_is_not_followed() {
    let dir = private_dir();
    let victim_dir = tempfile::tempdir().unwrap();
    let victim = victim_dir.path().join("victim");
    fs::write(&victim, "keep me").unwrap();
    std::os::unix::fs::symlink(&victim, dir.path().join(TEMP_FILE_NAME)).unwrap();
    let mut store = ProfileStore::open(dir.path());
    store.add(&input("Work")).unwrap();
    assert_eq!(fs::read_to_string(&victim).unwrap(), "keep me");
    assert!(
        !fs::symlink_metadata(dir.path().join(FILE_NAME))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn unwritable_directory_gives_io_error_and_keeps_old_file() {
    if nix_euid_is_root() {
        eprintln!("skipped: running as root (known limit 9)");
        return;
    }
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    store.add(&input("Old")).unwrap();
    let before = file(dir.path());
    let list = store.list().to_vec();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).unwrap();
    let result = store.add(&input("New"));
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(result, Err(StoreError::Io(ErrorKind::PermissionDenied)));
    assert_eq!(file(dir.path()), before);
    assert_eq!(store.list(), list.as_slice());
}

fn nix_euid_is_root() -> bool {
    std::process::Command::new("id")
        .arg("-u")
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
}

#[test]
fn non_regular_files_are_refused_without_blocking() {
    let dir = private_dir();
    let path = dir.path().join(FILE_NAME);
    fs::create_dir(&path).unwrap();
    assert_eq!(
        ProfileStore::open(dir.path()).load_error(),
        Some(&LoadError::NotRegularFile)
    );
    fs::remove_dir(&path).unwrap();
    let status = std::process::Command::new("mkfifo")
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        ProfileStore::open(dir.path()).load_error(),
        Some(&LoadError::NotRegularFile)
    );
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink("/dev/zero", &path).unwrap();
    assert_eq!(
        ProfileStore::open(dir.path()).load_error(),
        Some(&LoadError::NotRegularFile)
    );
}

#[test]
fn file_matches_memory_after_every_write() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    let check = |store: &ProfileStore| {
        assert_eq!(ProfileStore::open(dir.path()).list(), store.list());
    };
    let a = store.add(&input("A")).unwrap();
    check(&store);
    store.update(a, &input("A2")).unwrap();
    check(&store);
    let b = store.duplicate(a).unwrap();
    check(&store);
    store.delete(b).unwrap();
    check(&store);
    assert_eq!(store.list().len(), 1);
}

#[test]
fn refused_write_touches_no_file() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    let a = store.add(&input("A")).unwrap();
    let before = file(dir.path());
    let names = listing(dir.path());
    let mut bad = input("B");
    bad.username = "-u".into();
    assert!(matches!(store.add(&bad), Err(StoreError::Invalid(_))));
    assert_eq!(store.add(&input("a")), Err(not_unique()));
    let missing = ProfileId::new_v4();
    assert_eq!(store.delete(missing), Err(StoreError::NotFound(missing)));
    assert_eq!(store.duplicate(missing), Err(StoreError::NotFound(missing)));
    assert_eq!(file(dir.path()), before);
    assert_eq!(listing(dir.path()), names);
    assert!(store.get(a).is_some());
}

#[test]
fn store_errors_carry_no_values() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    let mut i = input("MarkerName");
    i.server_url = "markerhost.example".into();
    i.username = "markeruser".into();
    store.add(&i).unwrap();
    let mut errs = vec![store.add(&i).unwrap_err()];
    i.username = "-markeruser".into();
    errs.push(store.add(&i).unwrap_err());
    i.server_url = "http://markerhost".into();
    errs.push(store.add(&i).unwrap_err());
    for e in errs {
        let text = format!("{e} {e:?} {store:?}").to_lowercase();
        for m in ["markerhost", "markeruser", "markername"] {
            assert!(!text.contains(m), "{text}");
        }
    }
}

/// T1 (task 020), T5 (task 025), T8 (task 026): a v1 file loads with no write, and the next save
/// writes v4 with `auth = "password"`, the default routing and the default DNS on every Profile.
#[test]
fn v1_file_is_saved_back_as_v4() {
    let dir = private_dir();
    let text = format!(
        "{}\n[[profile]]\nid = \"6a7b8c9d-0e1f-4a2b-9c3d-4e5f6a7b8c9d\"\nname = \"Home\"\nserver_url = \"https://home.example\"\nusername = \"u\"\n",
        valid_text()
    );
    fs::write(dir.path().join(FILE_NAME), &text).unwrap();
    let mut store = ProfileStore::open(dir.path());
    assert!(store.load_error().is_none());
    assert_eq!(store.list().len(), 2);
    assert_eq!(file(dir.path()), text.as_bytes(), "load never writes");
    let id = ProfileId::parse(ID).unwrap();
    let mut changed = store.get(id).unwrap().fields().to_input();
    changed.name = "Work 2".into();
    store.update(id, &changed).unwrap();
    let saved = String::from_utf8(file(dir.path())).unwrap();
    assert!(saved.starts_with("schema_version = 5\n"), "{saved}");
    assert_eq!(saved.matches("auth = \"password\"").count(), 2, "{saved}");
    assert_eq!(saved.matches(DEFAULT_ROUTING).count(), 2, "{saved}");
    assert_eq!(saved.matches(DEFAULT_DNS).count(), 2, "{saved}");
    assert_eq!(ProfileStore::open(dir.path()).list(), store.list());
}

const DEFAULT_ROUTING: &str = "[profile.routing]\nmode = \"server\"\ninclude = []\nextra = []\n";
const DEFAULT_DNS: &str = "[profile.dns]\nmode = \"server\"\nservers = []\nsearch_domains = []\n";

/// T5 (task 025, AC1): a v2 file loads with no write and the default routing, and the next save
/// writes v4 with a `routing` table on every Profile; a routing change is kept.
#[test]
fn v2_file_is_saved_back_as_v4() {
    let dir = private_dir();
    let text = format!(
        "{}auth = \"sso\"\n\n[[profile]]\nid = \"6a7b8c9d-0e1f-4a2b-9c3d-4e5f6a7b8c9d\"\nname = \"Home\"\nserver_url = \"https://home.example\"\nusername = \"u\"\n",
        valid_text().replace("schema_version = 1", "schema_version = 2")
    );
    fs::write(dir.path().join(FILE_NAME), &text).unwrap();
    let mut store = ProfileStore::open(dir.path());
    assert!(store.load_error().is_none(), "{:?}", store.load_error());
    assert_eq!(file(dir.path()), text.as_bytes(), "load never writes");
    for p in store.list() {
        assert_eq!(
            p.fields().routing(),
            &ocui_core::profile::Routing::default()
        );
    }
    let id = ProfileId::parse(ID).unwrap();
    let mut changed = store.get(id).unwrap().fields().to_input();
    changed.routing.mode = Some("only".into());
    changed.routing.include = vec!["10.0.0.0/8".into()];
    store.update(id, &changed).unwrap();
    let saved = String::from_utf8(file(dir.path())).unwrap();
    assert!(saved.starts_with("schema_version = 5\n"), "{saved}");
    assert_eq!(saved.matches(DEFAULT_ROUTING).count(), 1, "{saved}");
    assert!(
        saved.contains(
            "[profile.routing]\nmode = \"only\"\ninclude = [\"10.0.0.0/8\"]\nextra = []\n"
        ),
        "{saved}"
    );
    let again = ProfileStore::open(dir.path());
    assert_eq!(again.list(), store.list());
    assert_eq!(
        again.get(id).unwrap().fields().auth(),
        ocui_core::profile::Auth::Sso
    );
}

/// T8 (task 026, AC1, §9b): a v3 file loads with no write and the default DNS (its routing
/// kept), and the next save writes v4 with a `dns` table on every Profile.
#[test]
fn v3_file_is_saved_back_as_v4() {
    let dir = private_dir();
    let text = format!(
        "{}[profile.routing]\nmode = \"only\"\ninclude = [\"10.0.0.0/8\"]\n\n[[profile]]\nid = \"6a7b8c9d-0e1f-4a2b-9c3d-4e5f6a7b8c9d\"\nname = \"Home\"\nserver_url = \"https://home.example\"\nusername = \"u\"\n",
        valid_text().replace("schema_version = 1", "schema_version = 3")
    );
    fs::write(dir.path().join(FILE_NAME), &text).unwrap();
    let mut store = ProfileStore::open(dir.path());
    assert!(store.load_error().is_none(), "{:?}", store.load_error());
    assert_eq!(file(dir.path()), text.as_bytes(), "load never writes");
    for p in store.list() {
        assert_eq!(p.fields().dns(), &ocui_core::profile::Dns::default());
    }
    let id = ProfileId::parse(ID).unwrap();
    assert_eq!(store.get(id).unwrap().fields().routing().include().len(), 1);
    let mut changed = store.get(id).unwrap().fields().to_input();
    changed.name = "Work 2".into();
    store.update(id, &changed).unwrap();
    let saved = String::from_utf8(file(dir.path())).unwrap();
    assert!(saved.starts_with("schema_version = 5\n"), "{saved}");
    assert_eq!(saved.matches(DEFAULT_DNS).count(), 2, "{saved}");
    assert_eq!(ProfileStore::open(dir.path()).list(), store.list());
}

/// T11 (task 026, AC1): a `custom` DNS change survives save and reload, stored normalised.
#[test]
fn dns_change_survives_save_and_reload() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    let mut i = input("Work");
    i.dns = ocui_core::profile::DnsInput {
        mode: Some("custom".into()),
        servers: vec!["9.9.9.9".into(), "2620:FE::FE".into()],
        search_domains: vec!["Corp.Example".into()],
    };
    let id = store.add(&i).unwrap();
    let again = ProfileStore::open(dir.path());
    assert_eq!(again.list(), store.list());
    let dns = again.get(id).unwrap().fields().dns().to_input();
    assert_eq!(
        dns,
        ocui_core::profile::DnsInput {
            mode: Some("custom".into()),
            servers: vec!["9.9.9.9".into(), "2620:fe::fe".into()],
            search_domains: vec!["corp.example".into()],
        }
    );
    let saved = String::from_utf8(file(dir.path())).unwrap();
    assert!(
        saved.contains("[profile.dns]\nmode = \"custom\"\nservers = [\"9.9.9.9\", \"2620:fe::fe\"]\nsearch_domains = [\"corp.example\"]\n"),
        "{saved}"
    );
}

/// T16 (task 032, §9b): a v4 file loads with the kill switch off and no write; the next save
/// writes v5 with both keys.
#[test]
fn v4_file_is_saved_back_as_v5() {
    let dir = private_dir();
    let v4 = valid_text().replace("schema_version = 1", "schema_version = 4");
    fs::write(dir.path().join(FILE_NAME), &v4).unwrap();
    let mut store = ProfileStore::open(dir.path());
    let id = ProfileId::parse(ID).unwrap();
    let p = store.get(id).unwrap();
    assert!(!p.fields().kill_switch() && !p.fields().allow_lan());
    assert_eq!(file(dir.path()), v4.as_bytes(), "no write on load");
    store.add(&input("Home")).unwrap();
    let text = String::from_utf8(file(dir.path())).unwrap();
    assert!(text.starts_with("schema_version = 5\n"), "{text}");
    assert_eq!(text.matches("\nkill_switch = false\n").count(), 2, "{text}");
    assert_eq!(text.matches("\nallow_lan = false\n").count(), 2, "{text}");
}

/// T16 (task 032): both flags survive a save and a reload.
#[test]
fn kill_switch_survives_save_and_reload() {
    let dir = private_dir();
    let mut store = ProfileStore::open(dir.path());
    let on = ProfileInput {
        kill_switch: true,
        allow_lan: true,
        ..input("Work")
    };
    let id = store.add(&on).unwrap();
    let only = ProfileInput {
        kill_switch: true,
        ..input("Home")
    };
    let home = store.add(&only).unwrap();
    let reopened = ProfileStore::open(dir.path());
    let f = reopened.get(id).unwrap().fields();
    assert!(f.kill_switch() && f.allow_lan());
    let h = reopened.get(home).unwrap().fields();
    assert!(h.kill_switch() && !h.allow_lan());
    assert_eq!(reopened.list(), store.list());
}
